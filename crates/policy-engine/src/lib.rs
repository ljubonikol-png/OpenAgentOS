use openagent_tool_api::{RiskClass, ToolDescriptor};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Allow,
    Deny,
    Ask,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyRule {
    pub tool_prefix: Option<String>,
    pub risk: Option<RiskClass>,
    pub decision: Decision,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct UserPolicy {
    pub rules: Vec<PolicyRule>,
    pub default_decision: Option<Decision>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyDecision {
    pub decision: Decision,
    pub reason: String,
}

impl UserPolicy {
    pub fn evaluate(&self, tool: &ToolDescriptor) -> PolicyDecision {
        for rule in &self.rules {
            let tool_match = rule
                .tool_prefix
                .as_ref()
                .is_none_or(|prefix| tool.name.starts_with(prefix));
            let risk_match = rule.risk.as_ref().is_none_or(|risk| risk == &tool.risk);
            if tool_match && risk_match {
                return PolicyDecision {
                    decision: rule.decision,
                    reason: format!("Matched policy rule for {}", tool.name),
                };
            }
        }
        let decision = self.default_decision.unwrap_or_else(|| match tool.risk {
            RiskClass::ReadOnly => Decision::Allow,
            RiskClass::ReversibleWrite => Decision::Ask,
            RiskClass::Destructive
            | RiskClass::Network
            | RiskClass::Credential
            | RiskClass::Privileged => Decision::Ask,
        });
        PolicyDecision {
            decision,
            reason: "Default user policy".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn privileged_tool_requires_approval_by_default() {
        let policy = UserPolicy::default();
        let tool = ToolDescriptor {
            name: "windows.service.stop".into(),
            description: "stop service".into(),
            input_schema: serde_json::json!({"type":"object"}),
            risk: RiskClass::Privileged,
            capabilities: vec![],
            timeout_ms: None,
        };
        assert_eq!(policy.evaluate(&tool).decision, Decision::Ask);
    }
}
