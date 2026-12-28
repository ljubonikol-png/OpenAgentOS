use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelCapabilities {
    pub streaming: bool,
    pub tool_calling: bool,
    pub vision: bool,
    pub json_mode: bool,
    pub context_window: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelTurn {
    pub text: Option<String>,
    pub tool_calls: Vec<ModelToolCall>,
    pub finished: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelMessage {
    pub role: String,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ModelToolCall>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

impl ModelMessage {
    pub fn text(role: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: role.into(),
            content: content.into(),
            tool_calls: None,
            tool_call_id: None,
        }
    }
    pub fn tool_result(call_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: "tool".into(),
            content: content.into(),
            tool_calls: None,
            tool_call_id: Some(call_id.into()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelRequest {
    pub messages: Vec<ModelMessage>,
    pub tools: Vec<Value>,
    pub model: Option<String>,
}

#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("provider not configured: {0}")]
    NotConfigured(String),
    #[error("provider request failed: {0}")]
    Request(String),
    #[error("provider does not support required capability: {0}")]
    Unsupported(String),
}

#[async_trait]
pub trait ModelProvider: Send + Sync {
    fn id(&self) -> &'static str;
    fn capabilities(&self) -> ModelCapabilities;
    async fn complete(&self, request: ModelRequest) -> Result<ModelTurn, ProviderError>;
}

#[derive(Clone)]
pub struct OpenAiCompatibleProvider {
    client: reqwest::Client,
    base_url: String,
    api_key: Option<String>,
    default_model: String,
    provider_id: &'static str,
}

impl OpenAiCompatibleProvider {
    pub fn new(
        base_url: impl Into<String>,
        api_key: Option<String>,
        model: impl Into<String>,
    ) -> Result<Self, ProviderError> {
        let base_url = base_url.into().trim_end_matches('/').to_string();
        if !(base_url.starts_with("https://")
            || base_url.starts_with("http://127.0.0.1")
            || base_url.starts_with("http://localhost")
            || base_url.starts_with("http://[::1]"))
        {
            return Err(ProviderError::NotConfigured(
                "Endpoint must use HTTPS, except loopback HTTP endpoints for local inference"
                    .into(),
            ));
        }
        let client = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(15))
            .timeout(std::time::Duration::from_secs(180))
            .build()
            .map_err(|e| ProviderError::Request(e.to_string()))?;
        Ok(Self {
            client,
            base_url,
            api_key,
            default_model: model.into(),
            provider_id: "openai_compatible",
        })
    }

    fn parse_response(body: Value) -> Result<ModelTurn, ProviderError> {
        let choice = body
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|v| v.first())
            .ok_or_else(|| ProviderError::Request("Response does not contain choices[0]".into()))?;
        let message = choice.get("message").ok_or_else(|| {
            ProviderError::Request("Response does not contain choices[0].message".into())
        })?;
        let text = message
            .get("content")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let mut tool_calls = Vec::new();
        if let Some(calls) = message.get("tool_calls").and_then(Value::as_array) {
            for call in calls {
                let id = call
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let function = call
                    .get("function")
                    .ok_or_else(|| ProviderError::Request("Tool call missing function".into()))?;
                let name = function
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        ProviderError::Request("Tool call missing function.name".into())
                    })?
                    .to_string();
                let raw = function
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let arguments = match raw {
                    Value::String(s) => serde_json::from_str(&s).map_err(|e| {
                        ProviderError::Request(format!("Invalid tool arguments JSON: {e}"))
                    })?,
                    other => other,
                };
                tool_calls.push(ModelToolCall {
                    id,
                    name,
                    arguments,
                });
            }
        }
        let finish_reason = choice
            .get("finish_reason")
            .and_then(Value::as_str)
            .unwrap_or("");
        Ok(ModelTurn {
            text,
            tool_calls,
            finished: finish_reason == "stop"
                || finish_reason == "length"
                || finish_reason == "content_filter",
        })
    }

    fn to_api_message(message: &ModelMessage) -> Value {
        let mut out = json!({"role":message.role,"content":message.content});
        if let Some(id) = &message.tool_call_id {
            out["tool_call_id"] = json!(id);
        }
        if let Some(calls) = &message.tool_calls {
            out["tool_calls"] = Value::Array(calls.iter().map(|c| json!({
                "id":c.id,"type":"function","function":{"name":c.name,"arguments":c.arguments.to_string()}
            })).collect());
        }
        out
    }
}

#[async_trait]
impl ModelProvider for OpenAiCompatibleProvider {
    fn id(&self) -> &'static str {
        self.provider_id
    }
    fn capabilities(&self) -> ModelCapabilities {
        ModelCapabilities {
            streaming: false,
            tool_calling: true,
            vision: false,
            json_mode: true,
            context_window: None,
        }
    }

    async fn complete(&self, request: ModelRequest) -> Result<ModelTurn, ProviderError> {
        let url = format!("{}/chat/completions", self.base_url);
        let mut payload = json!({
            "model": request.model.unwrap_or_else(|| self.default_model.clone()),
            "messages": request.messages.iter().map(Self::to_api_message).collect::<Vec<_>>(),
            "temperature": 0.2
        });
        if !request.tools.is_empty() {
            payload["tools"] = Value::Array(request.tools.iter().map(|tool| {
                let name = tool.get("name").and_then(Value::as_str).unwrap_or("unknown");
                let description = tool.get("description").and_then(Value::as_str).unwrap_or("");
                let parameters = tool.get("input_schema").cloned().unwrap_or_else(|| json!({"type":"object","properties":{}}));
                json!({"type":"function","function":{"name":name,"description":description,"parameters":parameters}})
            }).collect());
            payload["tool_choice"] = json!("auto");
        }
        let mut request_builder = self.client.post(url).json(&payload);
        if let Some(key) = &self.api_key {
            request_builder = request_builder.bearer_auth(key);
        }
        let response = request_builder
            .send()
            .await
            .map_err(|e| ProviderError::Request(e.to_string()))?;
        let status = response.status();
        let body: Value = response.json().await.map_err(|e| {
            ProviderError::Request(format!("HTTP {status}; invalid JSON response: {e}"))
        })?;
        if !status.is_success() {
            let message = body
                .get("error")
                .and_then(|e| e.get("message"))
                .and_then(Value::as_str)
                .unwrap_or("Provider returned an error");
            return Err(ProviderError::Request(format!("HTTP {status}: {message}")));
        }
        Self::parse_response(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_tool_calls_and_json_arguments() {
        let body = json!({"choices":[{"finish_reason":"tool_calls","message":{"role":"assistant","content":null,"tool_calls":[{"id":"call_1","type":"function","function":{"name":"filesystem.list_directory","arguments":"{\"path\":\"D:\\\\\"}"}}]}}]});
        let turn = OpenAiCompatibleProvider::parse_response(body).unwrap();
        assert!(!turn.finished);
        assert_eq!(turn.tool_calls.len(), 1);
        assert_eq!(turn.tool_calls[0].name, "filesystem.list_directory");
        assert_eq!(turn.tool_calls[0].arguments["path"], "D:\\");
    }

    #[test]
    fn parses_final_text_response() {
        let body = json!({"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":"completed"}}]});
        let turn = OpenAiCompatibleProvider::parse_response(body).unwrap();
        assert!(turn.finished);
        assert_eq!(turn.text.as_deref(), Some("completed"));
        assert!(turn.tool_calls.is_empty());
    }

    #[test]
    fn rejects_non_loopback_plain_http_endpoint() {
        assert!(OpenAiCompatibleProvider::new("http://example.com/v1", None, "model").is_err());
        assert!(OpenAiCompatibleProvider::new("http://127.0.0.1:11434/v1", None, "model").is_ok());
    }
}
