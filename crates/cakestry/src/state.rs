use anyhow::{Context, Result};
use async_openai::types::responses::Tool as OpenAITool;

use crate::config::{Config, Provider};

pub mod buffer;
pub mod session;
pub mod tool;

use buffer::TextBuffer;
use session::Session;
use tool::Tool;

#[derive(Default)]
pub struct State {
    pub sessions: Vec<Session>,
    pub session_index: usize,
    pub command_buffer: TextBuffer,

    pub providers: Vec<Provider>,
    pub tools: Vec<Tool>,

    pub tick: usize,
    pub should_exit: bool,
}

impl State {
    pub fn build(config: Config) -> Result<Self> {
        let tools = config
            .tools
            .unwrap_or_default()
            .into_iter()
            .map(Tool::from_config)
            .collect::<Result<Vec<_>>>()?;
        let providers = config.providers;

        let (provider_index, provider) = providers
            .iter()
            .enumerate()
            .find(|(_, v)| v.name == config.default_provider)
            .with_context(|| {
                format!(
                    "failed to find default provider {} in providers {:?}",
                    config.default_provider, providers
                )
            })?;
        let model_index = provider
            .models
            .iter()
            .position(|v| v == &provider.default_model)
            .with_context(|| {
                format!(
                    "failed to find default model {} in provider {:?}",
                    provider.default_model, provider
                )
            })?;

        let sessions = vec![Session::new(
            config.system_prompt,
            provider_index,
            model_index,
        )];

        Ok(Self {
            sessions,
            providers,
            tools,
            ..Default::default()
        })
    }

    /// Return the active session.
    pub fn session(&self) -> &Session {
        &self.sessions[self.session_index]
    }

    /// Return the active session.
    pub fn session_mut(&mut self) -> &mut Session {
        &mut self.sessions[self.session_index]
    }

    pub fn enabled_tools(&self) -> Vec<OpenAITool> {
        let mut tools: Vec<OpenAITool> = Vec::new();

        for tool in self.tools.iter() {
            match tool {
                Tool::Function { enabled, .. } | Tool::WebSearch { enabled, .. } => {
                    if *enabled {
                        tools.push(tool.into());
                    }
                }
            }
        }

        tools
    }

    pub fn model(&self) -> &str {
        let session = self.session();

        &self.providers[session.provider_index].models[session.model_index]
    }
}
