use std::cmp;
use std::num::NonZeroUsize;

use async_openai::types::responses::{EasyInputMessage, InputItem, InputParam, Role};

use super::buffer::TextBuffer;

pub mod turn;

use turn::{InvocationResult, Record, Turn};

#[derive(Default)]
pub enum Phase {
    #[default]
    Standby,
    Streaming {
        pending_tools: usize,
        staged_results: Vec<InvocationResult>,
    },
    Executing {
        pending_tools: NonZeroUsize,
    },
}

#[derive(Clone, Copy, Default)]
pub enum InteractionMode {
    #[default]
    Prompt,
    Command,
    Scroll,
}

#[derive(Default)]
pub struct Session {
    pub system_prompt: String,
    pub turns: Vec<Turn>,
    pub prompt_buffer: TextBuffer,
    pub provider_index: usize,
    pub model_index: usize,
    pub scroll: Scroll,
    pub phase: Phase,
    pub interaction_mode: InteractionMode,
}

#[derive(Default, Clone, Copy, Debug)]
pub struct Scroll {
    pub value: usize,
    pub limit: usize,
}

impl Session {
    pub fn new(system_prompt: String, provider_index: usize, model_index: usize) -> Self {
        Self {
            system_prompt,
            provider_index,
            model_index,
            ..Default::default()
        }
    }

    /// Return the latest turn.
    ///
    /// Panics if the session has no turns.
    pub fn last_turn_mut(&mut self) -> &mut Turn {
        self.turns
            .last_mut()
            .expect("the session should have at least one turn")
    }

    /// Push a record into the latest turn.
    ///
    /// Panics if the session has no turns.
    pub fn push_record(&mut self, record: Record) {
        self.last_turn_mut().records.push(record);
    }
}

impl Scroll {
    pub fn up(&mut self, delta: usize) {
        self.value = self.value.saturating_sub(delta);
    }

    pub fn down(&mut self, delta: usize) {
        self.value = cmp::min(self.value.saturating_add(delta), self.limit);
    }

    pub fn set_limit(&mut self, limit: usize) {
        self.limit = limit;
    }
}

impl From<&Session> for InputParam {
    fn from(value: &Session) -> Self {
        let mut input_items: Vec<InputItem> = Vec::with_capacity(
            1 + value
                .turns
                .iter()
                .map(|v| v.num_input_items())
                .sum::<usize>(),
        );

        input_items.push(
            EasyInputMessage {
                role: Role::System,
                content: value.system_prompt.clone().into(),
                ..Default::default()
            }
            .into(),
        );

        for turn in value.turns.iter() {
            input_items.extend(turn.input_items());
        }

        input_items.into()
    }
}
