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

#[cfg(windows)]
pub mod desktop_ui;
pub mod exec;
pub mod file_tools;
#[cfg(windows)]
pub mod job_tools;
#[cfg(windows)]
pub mod windows_tools;

pub mod process_tools;

#[cfg(windows)]
pub fn register_all_windows_tools(registry: &mut ToolRegistry) -> Result<(), RegistryError> {
    windows_tools::register_windows_core_tools(registry)?;
    registry.register(Arc::new(file_tools::FileEditTool))?;
    registry.register(Arc::new(file_tools::FileSearchTool))?;
    registry.register(Arc::new(job_tools::PowerShellJobTool::default()))?;
    registry.register(Arc::new(desktop_ui::DesktopUiTool))?;
    registry.register(Arc::new(desktop_ui::ChromeTool))?;
    process_tools::register_process_tools(registry)?;
    Ok(())
}
