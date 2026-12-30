use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use async_openai::types::responses::{FunctionTool, Tool as OpenAITool, WebSearchTool};
use serde::Deserialize;
use serde_json::Value;

use crate::config::Tool as ToolConfig;

#[derive(Debug)]
pub enum Tool {
    Function {
        name: String,
        description: Option<String>,
        parameters: Option<Value>,
        enabled: bool,
    },
    WebSearch {
        name: String,
        enabled: bool,
    },
}

#[derive(Deserialize)]
struct FunctionSchema {
    name: String,
    description: Option<String>,
    parameters: Option<Value>,
}

impl Tool {
    pub fn from_config(tool: ToolConfig) -> Result<Self> {
        match tool {
            ToolConfig::Function { schema, enabled } => build_function(&schema, enabled),
            ToolConfig::WebSearch { name, enabled } => Ok(Tool::WebSearch { name, enabled }),
        }
    }
}

impl From<&Tool> for OpenAITool {
    fn from(value: &Tool) -> Self {
        match value {
            Tool::Function {
                name,
                parameters,
                description,
                ..
            } => FunctionTool {
                name: name.clone(),
                parameters: parameters.clone(),
                description: description.clone(),
                ..Default::default()
            }
            .into(),
            Tool::WebSearch { .. } => WebSearchTool::default().into(),
        }
    }
}

fn build_function(schema_path: &Path, enabled: bool) -> Result<Tool> {
    let content = fs::read_to_string(schema_path).with_context(|| {
        format!(
            "failed to read tool schema from '{}'",
            schema_path.display()
        )
    })?;
    let schema: FunctionSchema = serde_json::from_str(&content).with_context(|| {
        format!(
            "failed to parse tool schema from '{}'",
            schema_path.display()
        )
    })?;

    if schema.parameters.as_ref().is_some_and(|v| !v.is_object()) {
        bail!(
            "expected `parameters` in '{}' to be a json object",
            schema_path.display()
        );
    }

    Ok(Tool::Function {
        name: schema.name,
        description: schema.description,
        parameters: schema.parameters,
        enabled,
    })
}
