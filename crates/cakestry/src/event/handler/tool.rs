use std::num::NonZeroUsize;

use crate::event::ToolEvent;
use crate::event::service::ResponseEventService;
use crate::state::State;
use crate::state::session::Phase;
use crate::state::session::turn::{InvocationResult, Record};

pub struct ToolEventHandler<'a> {
    resp_service: &'a ResponseEventService,
}

impl<'a> ToolEventHandler<'a> {
    pub fn new(resp_service: &'a ResponseEventService) -> Self {
        Self { resp_service }
    }

    pub fn handle(&self, event: ToolEvent, state: &mut State) {
        match state.session().phase {
            Phase::Standby => {
                // A background tool finished after the turn was aborted; drop the late result.
                tracing::debug!("dropping late tool event in standby phase");
            }
            Phase::Streaming { pending_tools } => match pending_tools {
                Some(n) if n > 0 => {
                    let session = state.session_mut();

                    session.push_record(event);
                    session.phase = Phase::Streaming {
                        pending_tools: Some(n - 1),
                    };
                }
                _ => panic!("session should have pending tools when receiving tool event"),
            },
            Phase::Executing { pending_tools } => {
                let session = state.session_mut();

                session.push_record(event);
                match NonZeroUsize::new(pending_tools.get() - 1) {
                    None => {
                        session.phase = Phase::Streaming {
                            pending_tools: None,
                        };
                        self.resp_service.create_responses(
                            state.session().into(),
                            state.enabled_tools(),
                            state.model().to_owned(),
                        );
                    }
                    Some(remain) => {
                        session.phase = Phase::Executing {
                            pending_tools: remain,
                        };
                    }
                }
            }
        }
    }
}

impl From<ToolEvent> for Record {
    fn from(value: ToolEvent) -> Self {
        let (call_id, content) = match value {
            ToolEvent::Success { call_id, output } => {
                let content = if output.status.success() {
                    match String::from_utf8(output.stdout) {
                        Ok(stdout) => stdout,
                        // from_utf8_lossy will insert signs to replace invalid characters, so clone
                        // must be used here.
                        Err(err) => String::from_utf8_lossy(err.as_bytes()).into_owned(),
                    }
                } else {
                    let stderr = String::from_utf8_lossy(&output.stderr);

                    match output.status.code() {
                        Some(code) => {
                            format!(
                                "error: process exited with code {}, with stderr {}",
                                code, stderr
                            )
                        }
                        None => {
                            format!(
                                "error: process terminated by signal, with stderr {}",
                                stderr
                            )
                        }
                    }
                };

                (call_id, content)
            }
            ToolEvent::Failure { call_id, error } => (call_id, error.to_string()),
        };

        Record::Tool(InvocationResult { call_id, content })
    }
}
