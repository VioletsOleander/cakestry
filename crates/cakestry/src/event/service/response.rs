use anyhow::Result;
use async_openai::Client;
use async_openai::config::OpenAIConfig;
use async_openai::error::OpenAIError;
use async_openai::types::responses::{CreateResponseArgs, InputParam, ResponseStreamEvent, Tool};
use crossbeam_channel::Sender;
use futures::stream::StreamExt;
use tokio::runtime::{Builder, Runtime};

use crate::state::State;

pub struct ResponseEventService {
    client: Client<OpenAIConfig>,
    sender: Sender<Result<ResponseStreamEvent, OpenAIError>>,
    runtime: Runtime,
}

impl ResponseEventService {
    pub fn build(
        state: &State,
        sender: Sender<Result<ResponseStreamEvent, OpenAIError>>,
    ) -> Result<Self> {
        let provider_index = state.sessions[state.session_index].provider_index;
        let provider = &state.providers[provider_index];

        let openai_config = OpenAIConfig::default()
            .with_api_key(provider.api_key.clone())
            .with_api_base(provider.base_url.clone());

        let client = Client::with_config(openai_config);
        let runtime = Builder::new_multi_thread().enable_all().build()?;

        Ok(Self {
            client,
            sender,
            runtime,
        })
    }

    // TODO: support cancellation
    pub fn create_responses(&self, input: InputParam, tools: Vec<Tool>, model: String) {
        // Request build error implies code logic error and therefore is unrecoverable.
        let request = CreateResponseArgs::default()
            .model(model)
            .input(input)
            .tools(tools)
            .stream(true)
            .build()
            .expect("model, input and tools should be enough to make CreateResponse");

        tracing::debug!("the request to be sent is: {:#?}", request);

        let client = self.client.clone();
        let sender = self.sender.clone();

        self.runtime.spawn(async move {
            let result = client.responses().create_stream(request).await;

            match result {
                Ok(mut stream) => {
                    while let Some(result) = stream.next().await {
                        tracing::debug!("received result: {:#?}", result);

                        sender
                            .send(result)
                            .expect("the response event channel should be connected");
                    }
                }
                Err(err) => sender
                    .send(Err(err))
                    .expect("the response event channel should be connected"),
            }
        });
    }
}
