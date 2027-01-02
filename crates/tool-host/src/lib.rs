use openagent_policy_engine::{Decision, UserPolicy};
use openagent_tool_api::{ComputerTool, ToolDescriptor};
use std::{collections::BTreeMap, sync::Arc};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum RegistryError {
    #[error("tool already registered: {0}")]
    Duplicate(String),
}

#[derive(Default, Clone)]
pub struct ToolRegistry {
    tools: BTreeMap<String, Arc<dyn ComputerTool>>,
}

impl ToolRegistry {
    pub fn register(&mut self, tool: Arc<dyn ComputerTool>) -> Result<(), RegistryError> {
        let name = tool.descriptor().name;
        if self.tools.contains_key(&name) {
            return Err(RegistryError::Duplicate(name));
        }
        self.tools.insert(name, tool);
        Ok(())
    }
    pub fn descriptors(&self) -> Vec<ToolDescriptor> {
        self.tools.values().map(|tool| tool.descriptor()).collect()
    }
    pub fn get(&self, name: &str) -> Option<Arc<dyn ComputerTool>> {
        self.tools.get(name).cloned()
    }
    pub fn len(&self) -> usize {
        self.tools.len()
    }
    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }
}

pub fn authorize(policy: &UserPolicy, descriptor: &ToolDescriptor) -> Result<(), String> {
    let decision = policy.evaluate(descriptor);
    match decision.decision {
        Decision::Allow => Ok(()),
        Decision::Deny => Err(format!("Denied by user policy: {}", decision.reason)),
        Decision::Ask => Err(format!("User approval required: {}", decision.reason)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_registry_is_valid() {
        assert!(ToolRegistry::default().is_empty());
    }
}

pub mod desktop_ui;
pub mod exec;
pub mod file_tools;
pub mod job_tools;
pub mod windows_tools;

pub mod process_tools;

/// Van Windowsa alat ostaje vidljiv u spisku, ali poziv vraca jasnu gresku.
#[cfg(not(windows))]
struct WindowsOnly<T>(T);

#[cfg(not(windows))]
#[async_trait::async_trait]
impl<T: ComputerTool> ComputerTool for WindowsOnly<T> {
    fn descriptor(&self) -> ToolDescriptor {
        self.0.descriptor()
    }
    async fn execute(
        &self,
        _input: serde_json::Value,
        _context: openagent_tool_api::ToolContext,
    ) -> openagent_tool_api::ToolOutcome {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        openagent_tool_api::ToolOutcome {
            kind: openagent_tool_api::ToolOutcomeKind::Unavailable,
            output: serde_json::json!({}),
            error: Some("This tool is only available on Windows".into()),
            started_unix_ms: now,
            finished_unix_ms: now,
        }
    }
}

#[cfg(windows)]
fn windows_only<T: ComputerTool + 'static>(tool: T) -> Arc<dyn ComputerTool> {
    Arc::new(tool)
}
#[cfg(not(windows))]
fn windows_only<T: ComputerTool + 'static>(tool: T) -> Arc<dyn ComputerTool> {
    Arc::new(WindowsOnly(tool))
}

pub fn register_all_windows_tools(registry: &mut ToolRegistry) -> Result<(), RegistryError> {
    windows_tools::register_windows_core_tools(registry)?;
    registry.register(Arc::new(file_tools::FileEditTool))?;
    registry.register(Arc::new(file_tools::FileSearchTool))?;
    registry.register(windows_only(job_tools::PowerShellJobTool::default()))?;
    registry.register(windows_only(desktop_ui::DesktopUiTool))?;
    registry.register(windows_only(desktop_ui::ChromeTool))?;
    process_tools::register_process_tools(registry)?;
    Ok(())
}
