use std::mem;
use std::num::NonZeroUsize;

use async_openai::error::OpenAIError;
use async_openai::types::responses::{
    OutputItem, ResponseOutputItemAddedEvent, ResponseOutputItemDoneEvent, ResponseStreamEvent,
    SummaryPart, SummaryTextContent, WebSearchToolCallAction,
};

use crate::event::service::tool::{LaunchError, ToolCall};
use crate::event::service::{ResponseEventService, TickEventService, ToolEventService};
use crate::state::State;
use crate::state::session::Phase;
use crate::state::session::turn::{
    InvocationContent, InvocationResult, Record, Response, ResponseContent, ResponseStatus, Turn,
};
use crate::state::tool::Tool;

pub struct ResponseEventHandler<'a> {
    resp_service: &'a ResponseEventService,
    tick_service: &'a TickEventService,
    tool_service: ToolEventService,
}

impl<'a> ResponseEventHandler<'a> {
    pub fn new(
        resp_service: &'a ResponseEventService,
        tick_service: &'a TickEventService,
        tool_service: ToolEventService,
    ) -> Self {
        Self {
            resp_service,
            tick_service,
            tool_service,
        }
    }

    pub fn handle(&self, event: Result<ResponseStreamEvent, OpenAIError>, state: &mut State) {
        match event {
            Ok(event) => self.handle_event(event, state),
            Err(error) => self.handle_error(error, state),
        };
    }

    fn handle_event(&self, event: ResponseStreamEvent, state: &mut State) {
        match event {
            ResponseStreamEvent::ResponseOutputItemAdded(event) => {
                self.handle_item_add(event, state)
            }
            ResponseStreamEvent::ResponseReasoningTextDelta(event) => {
                push_delta(
                    &event.delta,
                    |c| match c {
                        ResponseContent::Reason { content, .. } => {
                            Some(content.get_or_insert_default())
                        }
                        _ => None,
                    },
                    find_response(&event.item_id, state.session_mut().last_turn_mut()),
                );
            }
            ResponseStreamEvent::ResponseFunctionCallArgumentsDelta(event) => {
                push_delta(
                    &event.delta,
                    |c| match c {
                        ResponseContent::Invoke(InvocationContent::Function {
                            arguments, ..
                        }) => Some(arguments),
                        _ => None,
                    },
                    find_response(&event.item_id, state.session_mut().last_turn_mut()),
                );
            }
            ResponseStreamEvent::ResponseOutputTextDelta(event) => {
                push_delta(
                    &event.delta,
                    |c| match c {
                        ResponseContent::Answer(content) => Some(content),
                        _ => None,
                    },
                    find_response(&event.item_id, state.session_mut().last_turn_mut()),
                );
            }
            ResponseStreamEvent::ResponseOutputItemDone(event) => {
                self.handle_item_done(event, state)
            }
            ResponseStreamEvent::ResponseCompleted(_) => self.handle_completed(state),
            ResponseStreamEvent::ResponseIncomplete(_) | ResponseStreamEvent::ResponseFailed(_) => {
                self.abort(state)
            }
            _ => (),
        }
    }

    fn handle_error(&self, _error: OpenAIError, state: &mut State) {
        // TODO: raise a notification about error.
        self.abort(state);
    }

    fn handle_item_add(&self, event: ResponseOutputItemAddedEvent, state: &mut State) {
        match event.item {
            OutputItem::Reasoning(item) => state.session_mut().push_record(item.into()),
            OutputItem::FunctionCall(item) => state.session_mut().push_record(item.into()),
            OutputItem::WebSearchCall(item) => state.session_mut().push_record(item.into()),
            OutputItem::Message(item) => state.session_mut().push_record(item.into()),
            _ => (),
        }
    }

    fn handle_item_done(&self, event: ResponseOutputItemDoneEvent, state: &mut State) {
        match event.item {
            OutputItem::Reasoning(item) => {
                let id = item.id.as_ref().expect("reasoning item should have an id");
                let response = find_response(id, state.session_mut().last_turn_mut());

                response.status = item.status.map_or(ResponseStatus::Completed, Into::into);
                set_reasoning_summary(item.summary, response);
            }
            OutputItem::FunctionCall(item) => {
                let id = item
                    .id
                    .as_ref()
                    .expect("function call item should have an id");
                let response = find_response(id, state.session_mut().last_turn_mut());

                response.status = item.status.map_or(ResponseStatus::Completed, Into::into);
                self.launch_tool_call(item.into(), state);
            }
            OutputItem::WebSearchCall(item) => {
                let response = find_response(&item.id, state.session_mut().last_turn_mut());

                response.status = item.status.into();
                set_websearch_action(item.action, response);
            }
            OutputItem::Message(item) => {
                let response = find_response(&item.id, state.session_mut().last_turn_mut());

                response.status = item.status.into();
            }
            _ => (),
        }
    }

    fn handle_completed(&self, state: &mut State) {
        let session = state.session_mut();

        if let Phase::Streaming {
            pending_tools,
            staged_results,
        } = mem::take(&mut session.phase)
        {
            match NonZeroUsize::new(pending_tools) {
                None => {
                    if staged_results.is_empty() {
                        // No local tool was invoked in this stream; the entire turn is finished.
                        session.phase = Phase::Standby;
                        self.tick_service.dequeue();
                    } else {
                        // Local tools were invoked and finished; continue the turn immediately.
                        for result in staged_results {
                            session.push_record(result.into());
                        }

                        session.phase = Phase::Streaming {
                            pending_tools: 0,
                            staged_results: Vec::new(),
                        };

                        self.resp_service.create_responses(
                            state.session().into(),
                            state.enabled_tools(),
                            state.model().to_owned(),
                        );
                    }
                }
                Some(pending_tools) => {
                    // Local tools are still running; hand off continuation to `ToolEventHandler`.
                    for result in staged_results {
                        session.push_record(result.into());
                    }
                    session.phase = Phase::Executing { pending_tools };
                }
            }
        } else {
            panic!("session should be in streaming phase when response completes")
        }
    }

    // Mark all unfinished responses as incomplete and dequeue the turn's tick.
    fn abort(&self, state: &mut State) {
        for record in state.session_mut().last_turn_mut().records.iter_mut() {
            if let Record::Model(response) = record
                && let ResponseStatus::InProgress = response.status
            {
                response.status = ResponseStatus::Incomplete;
            }
        }

        // Guard against duplicate `abort` calls on the same stream.
        if !matches!(state.session().phase, Phase::Standby) {
            state.session_mut().phase = Phase::Standby;
            self.tick_service.dequeue();
        }
    }

    fn launch_tool_call(&self, call: ToolCall, state: &mut State) {
        let available_tools = state.tools.iter().filter_map(|v| match v {
            Tool::Function { name, enabled, .. } if *enabled => Some(name.as_str()),
            _ => None,
        });
        let result = self.tool_service.launch(call, available_tools);

        if let Phase::Streaming {
            pending_tools,
            staged_results,
        } = &mut state.session_mut().phase
        {
            match result {
                Ok(()) => *pending_tools += 1,
                Err(error) => staged_results.push(error.into()),
            }
        } else {
            panic!("session should be in streaming phase when launching tool call")
        }
    }
}

impl From<LaunchError> for InvocationResult {
    fn from(value: LaunchError) -> Self {
        InvocationResult {
            call_id: value.call_id,
            content: value.error.to_string(),
        }
    }
}

fn find_response<'a>(id: &str, turn: &'a mut Turn) -> &'a mut Response {
    turn.records
        .iter_mut()
        .rev()
        .find_map(|record| match record {
            Record::Model(response) if response.id == id => Some(response),
            _ => None,
        })
        .unwrap_or_else(|| panic!("turn should have a response with id `{id}`"))
}

fn push_delta(
    delta: &str,
    extract: impl FnOnce(&mut ResponseContent) -> Option<&mut String>,
    response: &mut Response,
) {
    extract(&mut response.content)
        .expect("response should have matched content kind for delta")
        .push_str(delta);
}

fn set_reasoning_summary(parts: Vec<SummaryPart>, response: &mut Response) {
    let ResponseContent::Reason { summary, .. } = &mut response.content else {
        panic!("response should have reason content");
    };

    *summary = parts
        .into_iter()
        .map(|SummaryPart::SummaryText(SummaryTextContent { text })| text)
        .collect();
}

fn set_websearch_action(action: Option<WebSearchToolCallAction>, response: &mut Response) {
    let ResponseContent::Invoke(InvocationContent::WebSearch { action: value }) =
        &mut response.content
    else {
        panic!("response should have websearch content");
    };

    *value = action;
}
