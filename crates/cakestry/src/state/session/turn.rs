use std::iter;

use async_openai::types::responses::{EasyInputMessage, InputItem, Role};

mod record;

pub use record::{
    InvocationContent, InvocationResult, Record, Response, ResponseContent, ResponseStatus,
};

pub struct Turn {
    pub prompt: String,
    pub records: Vec<Record>,
}

impl Turn {
    pub fn new(prompt: String) -> Self {
        Turn {
            prompt,
            records: Vec::new(),
        }
    }

    pub fn input_items(&self) -> impl Iterator<Item = InputItem> {
        let iterator = iter::once(InputItem::from(EasyInputMessage {
            role: Role::User,
            content: self.prompt.clone().into(),
            ..Default::default()
        }));

        iterator.chain(self.records.iter().map(InputItem::from))
    }

    pub fn num_input_items(&self) -> usize {
        1 + self.records.len()
    }
}
