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
    pub image_data_url: Option<String>,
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
            image_data_url: None,
            tool_calls: None,
            tool_call_id: None,
        }
    }
    pub fn tool_result(call_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: "tool".into(),
            content: content.into(),
            image_data_url: None,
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

/// Cost classification is an explicit user/provider configuration, not a claim
/// that a provider's service is universally free. Provider-side quotas and terms
/// continue to apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProviderCostClass {
    FreeOrIncluded,
    PotentiallyBillable,
}

/// A configured provider profile. Credentials remain inside the provider adapter
/// and are deliberately excluded from serializable profile metadata.
pub struct ProviderRoute {
    pub profile_id: String,
    pub provider: std::sync::Arc<dyn ModelProvider>,
    pub cost_class: ProviderCostClass,
    pub enabled: bool,
    pub priority: u16,
}

/// Routes model requests through independent provider profiles. The primary route
/// is always attempted first. Failover to a potentially billable route is disabled
/// unless the user explicitly enables it.
pub struct ProviderManager {
    routes: Vec<ProviderRoute>,
    primary_profile_id: String,
    allow_billable_fallback: bool,
}

impl ProviderManager {
    pub fn new(
        routes: Vec<ProviderRoute>,
        primary_profile_id: impl Into<String>,
        allow_billable_fallback: bool,
    ) -> Result<Self, ProviderError> {
        let primary_profile_id = primary_profile_id.into();
        if routes.is_empty() {
            return Err(ProviderError::NotConfigured(
                "At least one provider profile is required".into(),
            ));
        }
        let mut ids = std::collections::HashSet::new();
        for route in &routes {
            if route.profile_id.trim().is_empty() || !ids.insert(route.profile_id.clone()) {
                return Err(ProviderError::NotConfigured(
                    "Provider profile IDs must be non-empty and unique".into(),
                ));
            }
        }
        if !routes
            .iter()
            .any(|route| route.profile_id == primary_profile_id && route.enabled)
        {
            return Err(ProviderError::NotConfigured(
                "The selected primary provider profile does not exist or is disabled".into(),
            ));
        }
        Ok(Self {
            routes,
            primary_profile_id,
            allow_billable_fallback,
        })
    }

    pub fn primary_profile_id(&self) -> &str {
        &self.primary_profile_id
    }

    pub fn profile_ids(&self) -> Vec<&str> {
        self.routes
            .iter()
            .filter(|route| route.enabled)
            .map(|route| route.profile_id.as_str())
            .collect()
    }

    fn ordered_routes(&self) -> Vec<&ProviderRoute> {
        let mut routes: Vec<&ProviderRoute> = self
            .routes
            .iter()
            .filter(|route| route.enabled)
            .filter(|route| {
                route.profile_id == self.primary_profile_id
                    || route.cost_class == ProviderCostClass::FreeOrIncluded
                    || self.allow_billable_fallback
            })
            .collect();
        routes.sort_by_key(|route| (route.profile_id != self.primary_profile_id, route.priority));
        routes
    }
}

#[async_trait]
impl ModelProvider for ProviderManager {
    fn id(&self) -> &'static str {
        "provider_manager"
    }

    fn capabilities(&self) -> ModelCapabilities {
        self.routes
            .iter()
            .find(|route| route.profile_id == self.primary_profile_id)
            .map(|route| route.provider.capabilities())
            .unwrap_or(ModelCapabilities {
                streaming: false,
                tool_calling: false,
                vision: false,
                json_mode: false,
                context_window: None,
            })
    }

    async fn complete(&self, request: ModelRequest) -> Result<ModelTurn, ProviderError> {
        let routes = self.ordered_routes();
        let mut failures = Vec::new();
        for route in routes {
            match route.provider.complete(request.clone()).await {
                Ok(turn) => return Ok(turn),
                Err(error) => failures.push(format!(
                    "{} ({}): {}",
                    route.profile_id,
                    route.provider.id(),
                    error
                )),
            }
        }
        Err(ProviderError::Request(if failures.is_empty() {
            "No eligible provider profiles are enabled for this request".into()
        } else {
            format!(
                "All eligible provider profiles failed: {}",
                failures.join("; ")
            )
        }))
    }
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
        let base_url = base_url.into().trim().trim_end_matches('/').to_string();
        let parsed_url = reqwest::Url::parse(&base_url)
            .map_err(|e| ProviderError::NotConfigured(format!("Invalid provider endpoint: {e}")))?;
        let is_loopback_http = parsed_url.scheme() == "http"
            && matches!(
                parsed_url.host_str(),
                Some("127.0.0.1" | "localhost" | "[::1]" | "::1")
            );
        if (parsed_url.scheme() != "https" && !is_loopback_http)
            || !parsed_url.username().is_empty()
            || parsed_url.password().is_some()
            || parsed_url.query().is_some()
            || parsed_url.fragment().is_some()
            || parsed_url.host_str().is_none()
        {
            return Err(ProviderError::NotConfigured(
                "Endpoint must use HTTPS (loopback HTTP is allowed for local inference); embedded credentials, query strings, and fragments are not allowed".into(),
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

    /// Performs a low-cost connectivity check against the OpenAI-compatible
    /// models endpoint. This verifies network reachability and authentication,
    /// but does not guarantee that the selected model supports tool calling.
    pub async fn test_connection(&self) -> Result<(), ProviderError> {
        let url = format!("{}/models", self.base_url);
        let mut request = self.client.get(url);
        if let Some(key) = &self.api_key {
            request = request.bearer_auth(key);
        }
        let response = request
            .send()
            .await
            .map_err(|e| ProviderError::Request(format!("Connection test failed: {e}")))?;
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        if !status.is_success() {
            let detail = serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|v| {
                    v.get("error")
                        .and_then(|e| e.get("message"))
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
                .unwrap_or_else(|| body.chars().take(300).collect());
            return Err(ProviderError::Request(format!(
                "Connection test returned HTTP {status}: {}",
                if detail.is_empty() {
                    "no error details".into()
                } else {
                    detail
                }
            )));
        }
        // OpenAI-compatible endpoints should return a JSON object. Some
        // gateways return an empty body, so successful HTTP status is enough.
        if !body.trim().is_empty() {
            let parsed: Value = serde_json::from_str(&body).map_err(|e| {
                ProviderError::Request(format!("Connection test returned invalid JSON: {e}"))
            })?;
            if !parsed.is_object() {
                return Err(ProviderError::Request(
                    "Connection test returned an unexpected response format".into(),
                ));
            }
        }
        Ok(())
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
        if let Some(image) = &message.image_data_url {
            out["content"] = json!([{"type":"text","text":message.content},{"type":"image_url","image_url":{"url":image}}]);
        }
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
            vision: true,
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

    #[test]
    fn rejects_credentials_and_query_parameters_in_endpoint() {
        assert!(
            OpenAiCompatibleProvider::new("https://user:pass@example.com/v1", None, "model")
                .is_err()
        );
        assert!(
            OpenAiCompatibleProvider::new("https://example.com/v1?api_key=secret", None, "model")
                .is_err()
        );
    }

    struct StubProvider {
        name: &'static str,
        should_fail: bool,
    }

    #[async_trait]
    impl ModelProvider for StubProvider {
        fn id(&self) -> &'static str {
            self.name
        }
        fn capabilities(&self) -> ModelCapabilities {
            ModelCapabilities {
                streaming: false,
                tool_calling: true,
                vision: false,
                json_mode: true,
                context_window: Some(4096),
            }
        }
        async fn complete(&self, _request: ModelRequest) -> Result<ModelTurn, ProviderError> {
            if self.should_fail {
                Err(ProviderError::Request("simulated outage".into()))
            } else {
                Ok(ModelTurn {
                    text: Some(self.name.into()),
                    tool_calls: vec![],
                    finished: true,
                })
            }
        }
    }

    fn route(
        id: &str,
        name: &'static str,
        should_fail: bool,
        cost_class: ProviderCostClass,
        priority: u16,
    ) -> ProviderRoute {
        ProviderRoute {
            profile_id: id.into(),
            provider: std::sync::Arc::new(StubProvider { name, should_fail }),
            cost_class,
            enabled: true,
            priority,
        }
    }

    #[tokio::test]
    async fn manager_fails_over_to_free_or_included_profile() {
        let manager = ProviderManager::new(
            vec![
                route(
                    "primary",
                    "primary",
                    true,
                    ProviderCostClass::FreeOrIncluded,
                    0,
                ),
                route(
                    "backup",
                    "backup",
                    false,
                    ProviderCostClass::FreeOrIncluded,
                    10,
                ),
            ],
            "primary",
            false,
        )
        .unwrap();
        let result = manager
            .complete(ModelRequest {
                messages: vec![],
                tools: vec![],
                model: None,
            })
            .await
            .unwrap();
        assert_eq!(result.text.as_deref(), Some("backup"));
    }

    #[tokio::test]
    async fn manager_never_uses_billable_fallback_without_explicit_opt_in() {
        let manager = ProviderManager::new(
            vec![
                route(
                    "primary",
                    "primary",
                    true,
                    ProviderCostClass::FreeOrIncluded,
                    0,
                ),
                route(
                    "paid",
                    "paid",
                    false,
                    ProviderCostClass::PotentiallyBillable,
                    1,
                ),
            ],
            "primary",
            false,
        )
        .unwrap();
        let error = manager
            .complete(ModelRequest {
                messages: vec![],
                tools: vec![],
                model: None,
            })
            .await
            .unwrap_err();
        assert!(error.to_string().contains("primary"));
        assert!(!error.to_string().contains("paid"));
    }

    #[tokio::test]
    async fn manager_allows_billable_fallback_only_after_opt_in() {
        let manager = ProviderManager::new(
            vec![
                route(
                    "primary",
                    "primary",
                    true,
                    ProviderCostClass::FreeOrIncluded,
                    0,
                ),
                route(
                    "paid",
                    "paid",
                    false,
                    ProviderCostClass::PotentiallyBillable,
                    1,
                ),
            ],
            "primary",
            true,
        )
        .unwrap();
        let result = manager
            .complete(ModelRequest {
                messages: vec![],
                tools: vec![],
                model: None,
            })
            .await
            .unwrap();
        assert_eq!(result.text.as_deref(), Some("paid"));
    }

    #[test]
    fn manager_rejects_duplicate_or_missing_primary_profiles() {
        let duplicate = ProviderManager::new(
            vec![
                route("same", "a", false, ProviderCostClass::FreeOrIncluded, 0),
                route("same", "b", false, ProviderCostClass::FreeOrIncluded, 1),
            ],
            "same",
            false,
        );
        assert!(duplicate.is_err());
        let missing = ProviderManager::new(
            vec![route(
                "one",
                "a",
                false,
                ProviderCostClass::FreeOrIncluded,
                0,
            )],
            "missing",
            false,
        );
        assert!(missing.is_err());
    }
}

#[cfg(test)]
mod image_message_tests {
    use super::*;

    #[test]
    fn compatible_message_contains_image_and_text() {
        let mut message = ModelMessage::text("user", "Describe");
        message.image_data_url = Some("data:image/png;base64,AAAA".into());
        let payload = OpenAiCompatibleProvider::to_api_message(&message);
        assert_eq!(payload["content"][0]["text"], "Describe");
        assert_eq!(
            payload["content"][1]["image_url"]["url"],
            "data:image/png;base64,AAAA"
        );
    }
}
