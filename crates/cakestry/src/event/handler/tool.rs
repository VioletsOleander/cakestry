use std::fmt::Write;
use std::num::NonZeroUsize;
use std::process::Output;

use crate::event::ToolEvent;
use crate::event::service::ResponseEventService;
use crate::state::State;
use crate::state::session::Phase;
use crate::state::session::turn::InvocationResult;

pub struct ToolEventHandler<'a> {
    resp_service: &'a ResponseEventService,
}

impl<'a> ToolEventHandler<'a> {
    pub fn new(resp_service: &'a ResponseEventService) -> Self {
        Self { resp_service }
    }

    pub fn handle(&self, event: ToolEvent, state: &mut State) {
        let session = state.session_mut();

        match &mut session.phase {
            Phase::Standby => {
                // A background tool finished after the turn was aborted; drop the late result.
                tracing::debug!("dropping late tool event in standby phase");
            }
            Phase::Streaming {
                pending_tools,
                staged_results,
            } => {
                // The response stream is still active; stage the result.
                *pending_tools = pending_tools
                    .checked_sub(1)
                    .expect("session should have pending tools when receiving tool event");
                staged_results.push(event.into());
            }
            Phase::Executing { pending_tools } => {
                // The response stream has completed; append the result directly.
                match NonZeroUsize::new(pending_tools.get() - 1) {
                    None => {
                        session.push_record(InvocationResult::from(event).into());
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
                    Some(remain) => {
                        session.push_record(InvocationResult::from(event).into());
                        session.phase = Phase::Executing {
                            pending_tools: remain,
                        };
                    }
                }
            }
        }
    }
}

impl From<ToolEvent> for InvocationResult {
    fn from(value: ToolEvent) -> Self {
        let (call_id, content) = match value {
            ToolEvent::Success { call_id, output } => (call_id, format_output(output)),
            ToolEvent::Failure { call_id, error } => (call_id, error.to_string()),
        };

        InvocationResult { call_id, content }
    }
}

fn format_output(output: Output) -> String {
    let mut content = match output.status.code() {
        Some(code) => format!("exit_code: {code}\n"),
        None => "exit_status: terminated by signal\n".to_owned(),
    };

    for (label, bytes) in [("stdout", &output.stdout), ("stderr", &output.stderr)] {
        if !bytes.is_empty() {
            let text = String::from_utf8_lossy(bytes);
            let _ = writeln!(content, "{label}:\n{}", text);
        }
    }

    content
}
