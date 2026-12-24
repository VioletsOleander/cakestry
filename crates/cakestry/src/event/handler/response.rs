use async_openai::error::OpenAIError;
use async_openai::types::responses::{
    OutputItem, ResponseOutputItemAddedEvent, ResponseOutputItemDoneEvent, ResponseStreamEvent,
    SummaryPart, SummaryTextContent, WebSearchToolCallAction,
};

use crate::config::Tool;
use crate::event::service::tool::ToolCall;
use crate::event::service::{TickEventService, ToolEventService};
use crate::state::State;
use crate::state::session::turn::{
    Response, ResponseContent, ResponseStatus, ToolInvokeContent, Turn,
};

pub struct ResponseEventHandler<'a> {
    tick_service: &'a TickEventService,
    tool_service: ToolEventService,
}

impl<'a> ResponseEventHandler<'a> {
    pub fn new(tool_service: ToolEventService, tick_service: &'a TickEventService) -> Self {
        Self {
            tool_service,
            tick_service,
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
                    find_response(&event.item_id, last_turn(state)),
                );
            }
            ResponseStreamEvent::ResponseFunctionCallArgumentsDelta(event) => {
                push_delta(
                    &event.delta,
                    |c| match c {
                        ResponseContent::ToolInvoke(ToolInvokeContent::Function {
                            arguments,
                            ..
                        }) => Some(arguments),
                        _ => None,
                    },
                    find_response(&event.item_id, last_turn(state)),
                );
            }
            ResponseStreamEvent::ResponseOutputTextDelta(event) => {
                push_delta(
                    &event.delta,
                    |c| match c {
                        ResponseContent::Answer(content) => Some(content),
                        _ => None,
                    },
                    find_response(&event.item_id, last_turn(state)),
                );
            }
            ResponseStreamEvent::ResponseOutputItemDone(event) => {
                self.handle_item_done(event, state)
            }
            ResponseStreamEvent::ResponseCompleted(_) => {}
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
            OutputItem::Reasoning(item) => {
                push_response(item, state);
                self.enqueue_tick(state);
            }
            OutputItem::FunctionCall(item) => {
                push_response(item, state);
                self.enqueue_tick(state);
            }
            OutputItem::WebSearchCall(item) => {
                push_response(item, state);
                self.enqueue_tick(state);
            }
            OutputItem::Message(item) => {
                push_response(item, state);
                self.enqueue_tick(state);
            }
            _ => (),
        }
    }

    fn handle_item_done(&self, event: ResponseOutputItemDoneEvent, state: &mut State) {
        match event.item {
            OutputItem::Reasoning(item) => {
                let response = find_response(
                    &item.id.expect("reasoning item should have an id"),
                    last_turn(state),
                );

                response.status = item.status.map_or(ResponseStatus::Completed, Into::into);
                set_reasoning_summary(item.summary, response);

                self.dequeue_tick(state);
            }
            OutputItem::FunctionCall(item) => {
                let response = find_response(
                    &item.id.expect("function call item should have an id"),
                    last_turn(state),
                );

                response.status = item.status.map_or(ResponseStatus::Completed, Into::into);
                self.launch_tool_call(
                    ToolCall {
                        id: item.call_id,
                        name: item.name,
                        arguments: item.arguments,
                    },
                    state,
                );

                self.dequeue_tick(state);
            }
            OutputItem::WebSearchCall(item) => {
                let response = find_response(&item.id, last_turn(state));

                response.status = item.status.into();
                set_websearch_action(item.action, response);

                self.dequeue_tick(state);
            }
            OutputItem::Message(item) => {
                let response = find_response(&item.id, last_turn(state));

                response.status = item.status.into();

                self.dequeue_tick(state);
            }
            _ => (),
        }
    }

    // Mark all unfinished responses as incomplete and stop ticking.
    fn abort(&self, state: &mut State) {
        for response in last_turn(state).responses.iter_mut() {
            if let ResponseStatus::InProgress = response.status {
                response.status = ResponseStatus::Incomplete;
            }
        }

        state.tick_queue = 0;
        self.tick_service.stop();
    }

    fn launch_tool_call(&self, call: ToolCall, state: &mut State) {
        let available_tools = state.tools.iter().filter_map(|v| match v {
            Tool::Function { name, enabled, .. } if *enabled => Some(name),
            _ => None,
        });

        self.tool_service.run(call, available_tools);
    }

    fn enqueue_tick(&self, state: &mut State) {
        state.tick_queue += 1;

        if state.tick_queue == 1 {
            self.tick_service.start();
        }
    }

    fn dequeue_tick(&self, state: &mut State) {
        state.tick_queue -= 1;

        if state.tick_queue == 0 {
            self.tick_service.stop();
        }
    }
}

fn last_turn(state: &mut State) -> &mut Turn {
    state
        .session()
        .turns
        .last_mut()
        .expect("the session should have at least one turn")
}

fn push_response(item: impl Into<Response>, state: &mut State) {
    last_turn(state).responses.push(item.into());
}

fn find_response<'a>(id: &str, turn: &'a mut Turn) -> &'a mut Response {
    turn.responses
        .iter_mut()
        .rev()
        .find(|v| v.id.as_deref() == Some(id))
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
    let ResponseContent::ToolInvoke(ToolInvokeContent::WebSearch { action: value }) =
        &mut response.content
    else {
        panic!("response should have websearch content");
    };

    *value = action;
}
