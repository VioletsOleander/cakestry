use std::cmp;

use super::buffer::TextBuffer;

pub mod turn;

use turn::Turn;

#[derive(Clone, Copy, Default)]
pub enum Mode {
    #[default]
    Prompt,
    Command,
    Scroll,
}

#[derive(Default)]
pub struct Session {
    pub system_prompt: String,
    pub turns: Vec<Turn>,
    pub scroll: Scroll,
    pub prompt_buffer: TextBuffer,
    pub mode: Mode,
    pub provider_index: usize,
    pub model_index: usize,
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
