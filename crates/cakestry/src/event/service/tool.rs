use std::process::Command;
use std::thread;

use anyhow::{Context, Error, Result, anyhow, bail};
use async_openai::types::responses::FunctionToolCall;
use crossbeam_channel::Sender;
use serde_json::Value;

use crate::event::ToolEvent;

pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

pub struct LaunchError {
    pub call_id: String,
    pub error: Error,
}

pub struct ToolEventService {
    sender: Sender<ToolEvent>,
}

impl ToolEventService {
    pub fn new(sender: Sender<ToolEvent>) -> Self {
        Self { sender }
    }

    pub fn launch<'a>(
        &self,
        call: ToolCall,
        available_tools: impl Iterator<Item = &'a str>,
    ) -> Result<(), LaunchError> {
        let mut command = match build_command(&call, available_tools) {
            Ok(command) => command,
            Err(error) => {
                return Err(LaunchError {
                    call_id: call.id,
                    error,
                });
            }
        };
        let sender = self.sender.clone();

        thread::spawn(move || {
            let result = command
                .output()
                .with_context(|| format!("failed to run tool `{}`", call.name));

            let event = match result {
                Ok(output) => ToolEvent::Success {
                    call_id: call.id,
                    output,
                },
                Err(error) => ToolEvent::Failure {
                    call_id: call.id,
                    error,
                },
            };

            if sender.send(event).is_err() {
                tracing::debug!("tool event channel closed, dropping event");
            };
        });

        Ok(())
    }
}

impl From<FunctionToolCall> for ToolCall {
    fn from(value: FunctionToolCall) -> Self {
        Self {
            id: value.call_id,
            name: value.name,
            arguments: value.arguments,
        }
    }
}

fn build_command<'a>(
    call: &ToolCall,
    mut available_tools: impl Iterator<Item = &'a str>,
) -> Result<Command> {
    if !available_tools.any(|v| v == call.name) {
        bail!("tool `{}` is not available", call.name);
    }

    // Requirement for tool: accept no args or accept "--json <arguments>".
    // If "arguments" is too large, the os limit on argv size may be hit. See
    // "man execve".
    // For now, we do not consider it, if this situation happens in the future,
    // consider classifying tools into two types: 1. use argv 2. use stdin (to
    // avoid "arguments" too large to be passed in argv).
    let mut command = Command::new(&call.name);
    if let Some(args) = parse_args(&call.arguments)? {
        command.arg("--json").arg(args);
    }

    Ok(command)
}

fn parse_args(arguments: &str) -> Result<Option<&str>> {
    if arguments.trim().is_empty() {
        return Ok(None);
    }

    match serde_json::from_str::<Value>(arguments) {
        Ok(Value::Object(map)) if map.is_empty() => Ok(None),
        Ok(Value::Object(_)) => Ok(Some(arguments)),
        Ok(_) => Err(anyhow!(
            "expected arguments to be a json object, got: {arguments}"
        )),
        Err(err) => Err(anyhow!("failed to parse arguments as json: {err}")),
    }
}
