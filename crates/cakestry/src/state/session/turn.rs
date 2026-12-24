use std::iter;

use async_openai::types::responses::{
    EasyInputMessage, FunctionCallOutputItemParam, FunctionToolCall, InputItem, Item,
    OutputMessage, OutputMessageContent, OutputStatus, ReasoningItem, ReasoningItemContent,
    ReasoningTextContent, Role, SummaryPart, SummaryTextContent, WebSearchCallStatus,
    WebSearchToolCall, WebSearchToolCallAction,
};

pub struct Turn {
    pub prompt: String,
    pub responses: Vec<Response>,
}

pub struct Response {
    /// Server assigned output item id, or `None` for local tool result.
    pub id: Option<String>,
    pub status: ResponseStatus,
    pub content: ResponseContent,
}

#[derive(Clone, Copy)]
pub enum ResponseStatus {
    InProgress,
    Incomplete,
    Completed,
}

pub enum ResponseContent {
    Reason {
        content: Option<String>,
        // Vector of summary parts.
        summary: Vec<String>,
    },
    Answer(String),
    ToolInvoke(ToolInvokeContent),
    ToolResult {
        call_id: String,
        content: String,
    },
}

pub enum ToolInvokeContent {
    Function {
        call_id: String,
        name: String,
        arguments: String,
    },
    WebSearch {
        action: Option<WebSearchToolCallAction>,
    },
}

impl Turn {
    pub fn new(prompt: String) -> Self {
        Turn {
            prompt,
            responses: Vec::new(),
        }
    }

    pub fn input_items(&self) -> impl Iterator<Item = InputItem> {
        let iterator = iter::once(InputItem::from(EasyInputMessage {
            role: Role::User,
            content: self.prompt.clone().into(),
            ..Default::default()
        }));

        iterator.chain(self.responses.iter().map(InputItem::from))
    }

    pub fn num_input_items(&self) -> usize {
        1 + self.responses.len()
    }
}

// Response -> InputItem, used to replay the turn to the model.

impl From<&Response> for InputItem {
    fn from(value: &Response) -> Self {
        match &value.content {
            ResponseContent::Reason { content, summary } => Item::from(ReasoningItem {
                id: value.id.clone(),
                content: content.clone().map(|v| {
                    vec![ReasoningItemContent::ReasoningText(ReasoningTextContent {
                        text: v,
                    })]
                }),
                summary: summary
                    .iter()
                    .map(|v| SummaryPart::SummaryText(SummaryTextContent { text: v.clone() }))
                    .collect(),
                ..Default::default()
            })
            .into(),
            ResponseContent::Answer(content) => EasyInputMessage {
                role: Role::Assistant,
                content: content.clone().into(),
                ..Default::default()
            }
            .into(),
            ResponseContent::ToolInvoke(content) => {
                from_tool_invoke(value.id.clone(), content, value.status)
            }
            // Function call is managed locally so use the status type defined by us instead of openai sdk.
            // Actually, except for remote tool calls, all record's status should be managed locally.
            ResponseContent::ToolResult { call_id, content } => {
                from_tool_result(call_id.clone(), content.clone(), value.status)
            }
        }
    }
}

// Status conversions between local `ResponseStatus` and openai sdk status types.

impl From<ResponseStatus> for OutputStatus {
    fn from(value: ResponseStatus) -> Self {
        match value {
            ResponseStatus::InProgress => OutputStatus::InProgress,
            ResponseStatus::Incomplete => OutputStatus::Incomplete,
            ResponseStatus::Completed => OutputStatus::Completed,
        }
    }
}

impl From<OutputStatus> for ResponseStatus {
    fn from(value: OutputStatus) -> Self {
        match value {
            OutputStatus::InProgress => ResponseStatus::InProgress,
            OutputStatus::Incomplete => ResponseStatus::Incomplete,
            OutputStatus::Completed => ResponseStatus::Completed,
        }
    }
}

impl From<WebSearchCallStatus> for ResponseStatus {
    fn from(value: WebSearchCallStatus) -> Self {
        match value {
            // Treat a searching as inprogress.
            WebSearchCallStatus::InProgress | WebSearchCallStatus::Searching => {
                ResponseStatus::InProgress
            }
            WebSearchCallStatus::Completed => ResponseStatus::Completed,
            // Treat a failed as incomplete.
            WebSearchCallStatus::Incomplete | WebSearchCallStatus::Failed => {
                ResponseStatus::Incomplete
            }
        }
    }
}

impl From<ResponseStatus> for WebSearchCallStatus {
    fn from(value: ResponseStatus) -> Self {
        match value {
            ResponseStatus::InProgress => WebSearchCallStatus::InProgress,
            ResponseStatus::Incomplete => WebSearchCallStatus::Incomplete,
            ResponseStatus::Completed => WebSearchCallStatus::Completed,
        }
    }
}

// OutputItem -> Response, used to record items received from the stream.

impl From<ReasoningItem> for Response {
    fn from(value: ReasoningItem) -> Self {
        Response {
            id: value.id,
            status: value.status.map_or(ResponseStatus::InProgress, Into::into),
            content: ResponseContent::Reason {
                content: value.content.map(|v| {
                    v.into_iter()
                        .map(
                            |ReasoningItemContent::ReasoningText(ReasoningTextContent { text })| {
                                text
                            },
                        )
                        .collect()
                }),
                summary: value
                    .summary
                    .into_iter()
                    .map(|SummaryPart::SummaryText(SummaryTextContent { text })| text)
                    .collect(),
            },
        }
    }
}

impl From<FunctionToolCall> for Response {
    fn from(value: FunctionToolCall) -> Self {
        Response {
            id: value.id,
            status: value.status.map_or(ResponseStatus::InProgress, Into::into),
            content: ResponseContent::ToolInvoke(ToolInvokeContent::Function {
                call_id: value.call_id,
                name: value.name,
                arguments: value.arguments,
            }),
        }
    }
}

impl From<WebSearchToolCall> for Response {
    fn from(value: WebSearchToolCall) -> Self {
        Response {
            id: Some(value.id),
            status: value.status.into(),
            content: ResponseContent::ToolInvoke(ToolInvokeContent::WebSearch {
                action: value.action,
            }),
        }
    }
}

impl From<OutputMessage> for Response {
    fn from(value: OutputMessage) -> Self {
        Response {
            id: Some(value.id),
            status: value.status.into(),
            content: ResponseContent::Answer(
                value
                    .content
                    .into_iter()
                    .map(|v| match v {
                        OutputMessageContent::OutputText(text) => text.text,
                        OutputMessageContent::Refusal(refusal) => refusal.refusal,
                    })
                    .collect(),
            ),
        }
    }
}

// Helpers for `From<&Response> for InputItem`.

fn from_tool_invoke(
    id: Option<String>,
    content: &ToolInvokeContent,
    status: ResponseStatus,
) -> InputItem {
    match content {
        ToolInvokeContent::Function {
            call_id,
            name,
            arguments,
        } => Item::from(FunctionToolCall {
            id,
            call_id: call_id.clone(),
            name: name.clone(),
            arguments: arguments.clone(),
            status: Some(status.into()),
            ..Default::default()
        })
        .into(),
        ToolInvokeContent::WebSearch { action } => Item::from(WebSearchToolCall {
            id: id.expect("web search call should always carry a server-assigned id"),
            action: action.clone(),
            status: status.into(),
        })
        .into(),
    }
}

fn from_tool_result(call_id: String, content: String, status: ResponseStatus) -> InputItem {
    Item::from(FunctionCallOutputItemParam {
        call_id: Some(call_id),
        output: content.into(),
        status: Some(status.into()),
        id: None,
        namespace: None,
        caller: None,
        name: None,
    })
    .into()
}
