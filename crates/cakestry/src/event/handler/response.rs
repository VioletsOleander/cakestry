use async_openai::error::OpenAIError;
use async_openai::types::responses::{
    FunctionToolCall, OutputItem, ResponseFunctionCallArgumentsDeltaEvent,
    ResponseOutputItemAddedEvent, ResponseOutputItemDoneEvent, ResponseReasoningTextDeltaEvent,
    ResponseStreamEvent, ResponseTextDeltaEvent, WebSearchToolCall,
};

use crate::config::Tool;
use crate::event::service::{TickEventService, ToolEventService};
use crate::state::State;
use crate::state::session::record::{Record, ResponseContent, ResponseStatus, ToolInvokeContent};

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
                handle_reason_delta(event, state)
            }
            ResponseStreamEvent::ResponseFunctionCallArgumentsDelta(event) => {
                handle_args_delta(event, state)
            }
            ResponseStreamEvent::ResponseOutputTextDelta(event) => {
                handle_answer_delta(event, state)
            }
            ResponseStreamEvent::ResponseOutputItemDone(event) => {
                self.handle_item_done(event, state)
            }
            ResponseStreamEvent::ResponseCompleted(_) => {}
            ResponseStreamEvent::ResponseIncomplete(_) => {}
            ResponseStreamEvent::ResponseFailed(_) => {}
            _ => (),
        }
    }

    fn handle_error(&mut self, _error: OpenAIError, state: &mut State) {
        // TODO: raise a notification about error.
        // Errors are raised when we do not successfully receive a stream event, such kind of error
        // is only relevant to the host side and is not relevant to the model's context.
        self.tick_service.stop();
    }

    fn handle_item_add(&self, event: ResponseOutputItemAddedEvent, state: &mut State) {
        match event.item {
            OutputItem::Reasoning(item) => {
                push_record(item, state);
                self.enqueue_tick(state);
            }
            OutputItem::FunctionCall(item) => {
                push_record(item, state);
                self.enqueue_tick(state);
            }
            OutputItem::WebSearchCall(item) => {
                push_record(item, state);
                self.enqueue_tick(state);
            }
            OutputItem::Message(item) => push_record(item, state),
            _ => (),
        }
    }

    fn handle_item_done(&self, event: ResponseOutputItemDoneEvent, state: &mut State) {
        match event.item {
            OutputItem::Reasoning(item) => self.dequeue_tick(state),
            OutputItem::FunctionCall(item) => {
                self.handle_function_call(item, state);
                self.dequeue_tick(state);
            }
            OutputItem::WebSearchCall(item) => {
                handle_websearch_call(item, state);
                self.dequeue_tick(state);
            }
            _ => (),
        }
    }

    fn handle_function_call(&self, call: FunctionToolCall, state: &mut State) {
        let avaiable_functions = state.tools.iter().filter_map(|v| match v {
            Tool::Function { name, enabled, .. } if *enabled => Some(name),
            _ => None,
        });

        self.tool_service.run(call, avaiable_functions);
    }

    fn enqueue_tick(&self, state: &mut State) {
        state.tick_queue += 1;

        if state.tick_queue == 1 {
            self.tick_service.start();
        }
    }

    fn dequeue_tick(&self, state: &mut State) {
        state.tick_queue -= 1;

        if state.tick_queue == 1 {
            self.tick_service.stop();
        }
    }
}

fn push_record(item: impl Into<ResponseContent>, state: &mut State) {
    state.session().records.push(Record::Response {
        status: ResponseStatus::InProgress,
        content: item.into(),
    });
}

fn handle_reason_delta(event: ResponseReasoningTextDeltaEvent, state: &mut State) {
    for record in state.session().records.iter_mut().rev() {
        if let Record::Response {
            content: ResponseContent::Reason { content, .. },
            ..
        } = record
        {
            content.get_or_insert_default().push_str(&event.delta);
            return;
        }
    }

    unreachable!("there should exist a response record for reason")
}

fn handle_answer_delta(event: ResponseTextDeltaEvent, state: &mut State) {
    for record in state.session().records.iter_mut().rev() {
        if let Record::Response {
            content: ResponseContent::Answer(content),
            ..
        } = record
        {
            content.push_str(&event.delta);
            return;
        }
    }

    unreachable!("there should exist a response record for answer")
}

fn handle_args_delta(event: ResponseFunctionCallArgumentsDeltaEvent, state: &mut State) {
    for record in state.session().records.iter_mut().rev() {
        if let Record::Response {
            content:
                ResponseContent::ToolInvoke {
                    content: ToolInvokeContent::Function { arguments, .. },
                    ..
                },
            ..
        } = record
        {
            arguments.push_str(&event.delta);
            return;
        }
    }

    unreachable!("there should exist a response record for function tool invoke")
}

fn handle_websearch_call(call: WebSearchToolCall, state: &mut State) {
    for record in state.session().records.iter_mut().rev() {
        if let Record::Response {
            content:
                ResponseContent::ToolInvoke {
                    id,
                    content: ToolInvokeContent::WebSearch { action, status },
                },
            ..
        } = record
            && call.id == *id
        {
            *action = call.action;
            *status = call.status;
            return;
        }
    }

    unreachable!(
        "there should exist a response record for websearch tool invoke with id {}",
        call.id
    )
}
