use std::process::Command;
use std::thread;

use anyhow::{Context, Error, anyhow};
use async_openai::types::responses::FunctionToolCall;
use crossbeam_channel::Sender;
use serde_json::Value;

use crate::event::ToolEvent;

pub struct ToolEventService {
    sender: Sender<ToolEvent>,
}

impl ToolEventService {
    pub fn new(sender: Sender<ToolEvent>) -> Self {
        Self { sender }
    }

    pub fn run<'a>(
        &self,
        call: FunctionToolCall,
        avaiable_functions: impl Iterator<Item = &'a String>,
    ) {
        if !avaiable_functions.into_iter().any(|v| v == &call.name) {
            send_event(
                &self.sender,
                ToolEvent::Failure {
                    call_id: call.call_id,
                    error: anyhow!("function tool {} is not avaiable", call.name),
                },
            );
            return;
        }

        if let Ok(value) = serde_json::from_str::<Value>(&call.arguments)
            && let Some(args) = value.as_object()
        {
            // Requirement for tool: accept no args or accept "--json <arguments>".
            // If "arguments" is too large, the os limit on argv size may be hit. See
            // "man execve".
            // For now, we do not consider it, if this situation happens in the future,
            // consider classifying tools into two types: 1. use argv 2. use stdin (to
            // avoid "arguments" too large to be passed in argv)
            let mut command = Command::new(call.name);
            if !args.is_empty() {
                command.arg("--json").arg(call.arguments);
            };

            let sender = self.sender.clone();

            thread::spawn(move || {
                let result = command.output();

                match result.context("failed to start process") {
                    Ok(output) => send_event(
                        &sender,
                        ToolEvent::Success {
                            call_id: call.call_id,
                            output,
                        },
                    ),
                    Err(error) => send_event(
                        &sender,
                        ToolEvent::Failure {
                            call_id: call.call_id,
                            error,
                        },
                    ),
                };
            });
        } else {
            send_event(
                &self.sender,
                ToolEvent::Failure {
                    call_id: call.call_id,
                    error: anyhow!(
                        "failed to parse arguments {} as a valid json object",
                        call.arguments
                    ),
                },
            );
        }
    }

    fn send_failure(&self, call_id: String, error: Error) {
        self.sender
            .send(ToolEvent::Failure { call_id, error })
            .expect("the tool event channel should be connected");
    }
}

fn send_event(sender: &Sender<ToolEvent>, event: ToolEvent) {
    sender
        .send(event)
        .expect("the tool event channel should be connected");
}
