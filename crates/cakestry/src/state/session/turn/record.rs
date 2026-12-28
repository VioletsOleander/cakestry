use async_openai::types::responses::{
    EasyInputMessage, FunctionCallOutputItemParam, FunctionToolCall, InputItem, Item,
    OutputMessage, OutputMessageContent, OutputStatus, ReasoningItem, ReasoningItemContent,
    ReasoningTextContent, Role, SummaryPart, SummaryTextContent, WebSearchCallStatus,
    WebSearchToolCall, WebSearchToolCallAction,
};

pub enum Record {
    Model(Response),
    Tool(InvocationResult),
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
    Invoke(InvocationContent),
}

pub enum InvocationContent {
    Function {
        call_id: String,
        name: String,
        arguments: String,
    },
    WebSearch {
        action: Option<WebSearchToolCallAction>,
    },
}

impl From<Response> for Record {
    fn from(value: Response) -> Self {
        Record::Model(value)
    }
}

impl From<InvocationResult> for Record {
    fn from(value: InvocationResult) -> Self {
        Record::Tool(value)
    }
}

impl From<ReasoningItem> for Record {
    fn from(value: ReasoningItem) -> Self {
        Record::Model(value.into())
    }
}

impl From<FunctionToolCall> for Record {
    fn from(value: FunctionToolCall) -> Self {
        Record::Model(value.into())
    }
}

impl From<WebSearchToolCall> for Record {
    fn from(value: WebSearchToolCall) -> Self {
        Record::Model(value.into())
    }
}

impl From<OutputMessage> for Record {
    fn from(value: OutputMessage) -> Self {
        Record::Model(value.into())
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

pub struct Response {
    pub id: String,
    pub status: ResponseStatus,
    pub content: ResponseContent,
}

pub struct InvocationResult {
    pub call_id: String,
    pub content: String,
}

impl From<ReasoningItem> for Response {
    fn from(value: ReasoningItem) -> Self {
        Response {
            id: value.id.expect("reasoning item should have an id"),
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
            id: value.id.expect("function call item should have an id"),
            status: value.status.map_or(ResponseStatus::InProgress, Into::into),
            content: ResponseContent::Invoke(InvocationContent::Function {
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
            id: value.id,
            status: value.status.into(),
            content: ResponseContent::Invoke(InvocationContent::WebSearch {
                action: value.action,
            }),
        }
    }
}

impl From<OutputMessage> for Response {
    fn from(value: OutputMessage) -> Self {
        Response {
            id: value.id,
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

impl From<&Record> for InputItem {
    fn from(value: &Record) -> Self {
        match value {
            Record::Model(response) => response.into(),
            Record::Tool(result) => result.into(),
        }
    }
}

impl From<&Response> for InputItem {
    fn from(value: &Response) -> Self {
        match &value.content {
            ResponseContent::Reason { content, summary } => Item::from(ReasoningItem {
                id: Some(value.id.clone()),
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
            ResponseContent::Invoke(content) => match content {
                InvocationContent::Function {
                    call_id,
                    name,
                    arguments,
                } => Item::from(FunctionToolCall {
                    id: Some(value.id.clone()),
                    call_id: call_id.clone(),
                    name: name.clone(),
                    arguments: arguments.clone(),
                    status: Some(value.status.into()),
                    ..Default::default()
                })
                .into(),
                InvocationContent::WebSearch { action } => Item::from(WebSearchToolCall {
                    id: value.id.clone(),
                    action: action.clone(),
                    status: value.status.into(),
                })
                .into(),
            },
        }
    }
}

impl From<&InvocationResult> for InputItem {
    fn from(value: &InvocationResult) -> Self {
        Item::from(FunctionCallOutputItemParam {
            call_id: Some(value.call_id.clone()),
            output: value.content.clone().into(),
            status: Some(OutputStatus::Completed),
            id: None,
            namespace: None,
            caller: None,
            name: None,
        })
        .into()
    }
}

impl From<ResponseStatus> for OutputStatus {
    fn from(value: ResponseStatus) -> Self {
        match value {
            ResponseStatus::InProgress => OutputStatus::InProgress,
            ResponseStatus::Incomplete => OutputStatus::Incomplete,
            ResponseStatus::Completed => OutputStatus::Completed,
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
