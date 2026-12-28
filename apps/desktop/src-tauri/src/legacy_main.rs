mod credential_vault;
mod instance;
mod mcp_profiles;
mod mcp_tools;
mod memory;
mod task_history;

use openagent_agent_runtime::AgentRuntime;
use openagent_core::TaskRecord;
use openagent_model_providers::{ModelProvider, OpenAiCompatibleProvider};
use openagent_policy_engine::UserPolicy;
use openagent_tool_host::ToolRegistry;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tauri::Emitter;
use tauri::State;
use tokio::sync::Mutex;

#[derive(Default)]
struct AppState {
    mcp_warnings: Mutex<Vec<String>>,
    active_tasks: Mutex<HashMap<String, Arc<AtomicBool>>>,
    active_teams: Mutex<std::collections::HashSet<String>>,
    runtime: Mutex<Option<Arc<AgentRuntime>>>,
    provider_id: Mutex<Option<String>>,
    provider_verified: Mutex<bool>,
    provider_error: Mutex<Option<String>>,
    credential_saved: Mutex<bool>,
    selected_provider: Mutex<Option<String>>,
}

#[derive(Serialize)]
struct ProviderStatus {
    configured: bool,
    verified: bool,
    provider: Option<String>,
    provider_key: Option<String>,
    capabilities: usize,
    verification_error: Option<String>,
    credential_saved: bool,
}

fn validate_provider_key(value: &str) -> Result<&'static str, String> {
    match value {
        "openai" => Ok("openai"),
        "gemini" => Ok("gemini"),
        "openrouter" => Ok("openrouter"),
        _ => Err("Unsupported provider. Select OpenAI, Gemini, or OpenRouter.".into()),
    }
}

#[tauri::command]
async fn configure_provider(
    state: State<'_, AppState>,
    provider_key: String,
    base_url: String,
    api_key: Option<String>,
    model: String,
) -> Result<ProviderStatus, String> {
    let profile = validate_provider_key(&provider_key)?;
    if model.trim().is_empty() {
        return Err("Model ID cannot be empty".into());
    }
    if base_url.trim().is_empty() {
        return Err("Provider endpoint cannot be empty".into());
    }

    let supplied_key = api_key.filter(|value| !value.trim().is_empty());
    let (effective_key, credential_saved) = if let Some(key) = supplied_key.as_ref() {
        (Some(key.trim().to_owned()), true)
    } else {
        #[cfg(windows)]
        {
            let stored = credential_vault::read(profile)?;
            let saved = stored.is_some();
            (stored, saved)
        }
        #[cfg(not(windows))]
        {
            (None, false)
        }
    };

    let concrete_provider = OpenAiCompatibleProvider::new(base_url, effective_key, model)
        .map_err(|error| error.to_string())?;
    if let Some(key) = supplied_key.as_ref() {
        credential_vault::save(profile, key.trim())?;
    }
    let verification_error = concrete_provider
        .test_connection()
        .await
        .err()
        .map(|error| error.to_string());
    let verified = verification_error.is_none();
    let provider: Arc<dyn ModelProvider> = Arc::new(concrete_provider);

    let mut registry = ToolRegistry::default();
    #[cfg(windows)]
    openagent_tool_host::register_all_windows_tools(&mut registry)
        .map_err(|error| error.to_string())?;
    #[cfg(not(windows))]
    openagent_tool_host::process_tools::register_process_tools(&mut registry)
        .map_err(|error| error.to_string())?;

    let warnings = match mcp_profiles::list() {
        Ok(profiles) => mcp_tools::register_profiles(&mut registry, profiles).await,
        Err(error) => vec![format!("MCP profiles: {error}")],
    };
    *state.mcp_warnings.lock().await = warnings;

    let count = registry.len();
    let checkpoint_dir = std::path::PathBuf::from(
        std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is unavailable")?,
    )
    .join("OpenAgentOS")
    .join("checkpoints");
    let runtime = Arc::new(
        AgentRuntime::new(provider.clone(), registry, UserPolicy::default())
            .with_checkpoints(checkpoint_dir),
    );
    *state.runtime.lock().await = Some(runtime);
    *state.provider_id.lock().await = Some(provider.id().to_string());
    *state.provider_verified.lock().await = verified;
    *state.provider_error.lock().await = verification_error.clone();
    *state.credential_saved.lock().await = credential_saved;
    *state.selected_provider.lock().await = Some(profile.to_string());

    Ok(ProviderStatus {
        configured: true,
        verified,
        provider: Some(provider.id().to_string()),
        provider_key: Some(profile.to_string()),
        capabilities: count,
        verification_error,
        credential_saved,
    })
}

#[tauri::command]
async fn forget_provider_credential(
    state: State<'_, AppState>,
    provider_key: String,
) -> Result<(), String> {
    let profile = validate_provider_key(&provider_key)?;
    credential_vault::delete(profile)?;
    if state.selected_provider.lock().await.as_deref() == Some(profile) {
        *state.credential_saved.lock().await = false;
    }
    Ok(())
}

#[tauri::command]
async fn provider_status(state: State<'_, AppState>) -> Result<ProviderStatus, String> {
    let provider = state.provider_id.lock().await.clone();
    let provider_key = state.selected_provider.lock().await.clone();
    let count = state
        .runtime
        .lock()
        .await
        .as_ref()
        .map(|runtime| runtime.tools.len())
        .unwrap_or(0);
    let verified = *state.provider_verified.lock().await;
    let verification_error = state.provider_error.lock().await.clone();
    let credential_saved = *state.credential_saved.lock().await;
    Ok(ProviderStatus {
        configured: provider.is_some(),
        verified,
        provider,
        provider_key,
        capabilities: count,
        verification_error,
        credential_saved,
    })
}

#[tauri::command]
async fn run_agent_task(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    prompt: String,
    memory_ids: Option<Vec<String>>,
) -> Result<TaskRecord, String> {
    if prompt.trim().is_empty() {
        return Err("Task prompt cannot be empty".into());
    }
    let runtime = state
        .runtime
        .lock()
        .await
        .clone()
        .ok_or_else(|| "Configure an AI provider first".to_string())?;
    let context = memory::selected_context(memory_ids.as_deref().unwrap_or_default())?;
    let task = TaskRecord::new(prompt);
    task_history::append(&task)?;
    let id = task.id.0.to_string();
    let cancelled = Arc::new(AtomicBool::new(false));
    state
        .active_tasks
        .lock()
        .await
        .insert(id.clone(), cancelled.clone());
    let _ = app.emit("task-started", &id);
    let mut failed = task.clone();
    let outcome = runtime
        .run_task_with_context(task, context, || cancelled.load(Ordering::Relaxed))
        .await;
    state.active_tasks.lock().await.remove(&id);
    match outcome {
        Err(openagent_agent_runtime::RuntimeError::Cancelled) => {
            failed.status = openagent_core::TaskStatus::Cancelled;
            failed.touch();
            task_history::append(&failed)?;
            Ok(failed)
        }
        Ok(result) => {
            task_history::append(&result)?;
            Ok(result)
        }
        Err(error) => {
            failed.status = openagent_core::TaskStatus::Failed;
            failed.touch();
            task_history::append(&failed)?;
            Err(error.to_string())
        }
    }
}

#[tauri::command]
async fn resume_checkpoint(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    task_id: String,
) -> Result<TaskRecord, String> {
    let runtime = state
        .runtime
        .lock()
        .await
        .clone()
        .ok_or("Configure an AI provider first")?;
    let previous = task_history::list()?
        .into_iter()
        .find(|task| task.id.0.to_string() == task_id)
        .ok_or("Task not found")?;
    if !matches!(
        previous.status,
        openagent_core::TaskStatus::Paused | openagent_core::TaskStatus::Failed
    ) {
        return Err("Only paused or failed tasks can be resumed".into());
    }
    let cancelled = Arc::new(AtomicBool::new(false));
    {
        let mut active = state.active_tasks.lock().await;
        if active.contains_key(&task_id) {
            return Err("Task is already running".into());
        }
        active.insert(task_id.clone(), cancelled.clone());
    }
    let _ = app.emit("task-started", &task_id);
    let outcome = runtime
        .resume_checkpoint(&task_id, || cancelled.load(Ordering::Relaxed))
        .await;
    state.active_tasks.lock().await.remove(&task_id);
    let result = match outcome {
        Ok(task) => task,
        Err(openagent_agent_runtime::RuntimeError::Cancelled) => {
            let mut task = previous;
            task.status = openagent_core::TaskStatus::Cancelled;
            task.touch();
            task
        }
        Err(error) => return Err(error.to_string()),
    };
    task_history::append(&result)?;
    Ok(result)
}

#[tauri::command]
async fn cancel_task(state: State<'_, AppState>, task_id: String) -> Result<(), String> {
    let tasks = state.active_tasks.lock().await;
    let flag = tasks.get(&task_id).ok_or("Task is not running")?;
    flag.store(true, Ordering::Relaxed);
    Ok(())
}

#[tauri::command]
async fn resolve_approval(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    task_id: String,
    approve: bool,
) -> Result<TaskRecord, String> {
    let runtime = state
        .runtime
        .lock()
        .await
        .clone()
        .ok_or_else(|| "No active runtime".to_string())?;
    let previous = task_history::list()?
        .into_iter()
        .find(|task| task.id.0.to_string() == task_id)
        .ok_or_else(|| "Task not found in history".to_string())?;
    let cancelled = Arc::new(AtomicBool::new(false));
    {
        let mut tasks = state.active_tasks.lock().await;
        if tasks.contains_key(&task_id) {
            return Err("Task is already running".into());
        }
        tasks.insert(task_id.clone(), cancelled.clone());
    }
    let _ = app.emit("task-started", &task_id);
    let outcome = runtime
        .resume_pending(&task_id, approve, || cancelled.load(Ordering::Relaxed))
        .await;
    state.active_tasks.lock().await.remove(&task_id);
    let result = match outcome {
        Ok(task) => task,
        Err(openagent_agent_runtime::RuntimeError::Cancelled) => {
            let mut task = previous;
            task.status = openagent_core::TaskStatus::Cancelled;
            task.touch();
            task
        }
        Err(error) => return Err(error.to_string()),
    };
    task_history::append(&result)?;
    Ok(result)
}

#[tauri::command]
async fn pending_approvals(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    match state.runtime.lock().await.as_ref() {
        Some(runtime) => Ok(runtime.pending_approval_ids().await),
        None => Ok(Vec::new()),
    }
}

#[tauri::command]
fn task_history_list() -> Result<task_history::HistoryReport, String> {
    task_history::report()
}

#[tauri::command]
fn memory_list() -> Result<Vec<memory::MemoryNote>, String> {
    memory::list()
}

#[tauri::command]
fn memory_add(text: String) -> Result<memory::MemoryNote, String> {
    memory::add(text)
}

#[tauri::command]
async fn mcp_inspect() -> Result<openagent_mcp::Inspection, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let installed = exe
        .parent()
        .ok_or("Application directory unavailable")?
        .join(format!("openagent-mcp{}", std::env::consts::EXE_SUFFIX));
    let path = if installed.is_file() {
        installed
    } else if cfg!(debug_assertions) {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("binaries")
            .join(format!(
                "openagent-mcp-{}{}",
                env!("OPENAGENT_TARGET"),
                std::env::consts::EXE_SUFFIX
            ))
    } else {
        return Err("Bundled MCP server not found".into());
    };
    tokio::time::timeout(
        std::time::Duration::from_secs(20),
        openagent_mcp::inspect_stdio(&path),
    )
    .await
    .map_err(|_| "MCP inspection timed out".to_string())?
}

#[tauri::command]
async fn mcp_discover_http(endpoint: String) -> Result<openagent_mcp::HttpDiscovery, String> {
    if endpoint.trim().is_empty() {
        return Err("MCP endpoint cannot be empty".into());
    }
    tokio::time::timeout(
        std::time::Duration::from_secs(20),
        openagent_mcp::discover_http(endpoint.trim()),
    )
    .await
    .map_err(|_| "MCP discovery timed out".to_string())?
}

#[tauri::command]
fn mcp_profiles_list() -> Result<Vec<mcp_profiles::McpProfile>, String> {
    mcp_profiles::list()
}

#[tauri::command]
fn mcp_profile_add(name: String, endpoint: String) -> Result<mcp_profiles::McpProfile, String> {
    mcp_profiles::add(name.trim().into(), endpoint.trim().into())
}

#[tauri::command]
async fn mcp_call_http(
    endpoint: String,
    name: String,
    arguments: serde_json::Map<String, serde_json::Value>,
) -> Result<serde_json::Value, String> {
    tokio::time::timeout(
        std::time::Duration::from_secs(60),
        openagent_mcp::call_http(endpoint.trim(), name, arguments),
    )
    .await
    .map_err(|_| "MCP tool call timed out; execution outcome is unknown".to_string())?
}

#[derive(Deserialize)]
struct TeamInput {
    role: String,
    instruction: String,
}

#[tauri::command]
async fn run_agent_team(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    members: Vec<TeamInput>,
    memory_ids: Option<Vec<String>>,
) -> Result<Vec<openagent_agent_runtime::TeamOutcome>, String> {
    if members.is_empty()
        || members
            .iter()
            .any(|m| m.role.trim().is_empty() || m.instruction.trim().is_empty())
    {
        return Err("Each team member needs a role and instruction".into());
    }
    let runtime = state
        .runtime
        .lock()
        .await
        .clone()
        .ok_or("Configure an AI provider first")?;
    let context = memory::selected_context(memory_ids.as_deref().unwrap_or_default())?;
    let assignments: Vec<_> = members
        .into_iter()
        .map(|member| openagent_agent_runtime::TeamAssignment {
            role: member.role,
            task: TaskRecord::new(member.instruction),
            context: context.clone(),
        })
        .collect();
    for assignment in &assignments {
        task_history::append(&assignment.task)?;
    }
    let ids: Vec<String> = assignments
        .iter()
        .map(|a| a.task.id.0.to_string())
        .collect();
    let cancelled = Arc::new(AtomicBool::new(false));
    {
        let mut active = state.active_tasks.lock().await;
        for id in &ids {
            active.insert(id.clone(), cancelled.clone());
        }
    }
    state.active_teams.lock().await.extend(ids.iter().cloned());
    let _ = app.emit("team-started", &ids);
    let outcomes = openagent_agent_runtime::run_team(runtime, assignments, cancelled).await;
    {
        let mut active = state.active_tasks.lock().await;
        for id in &ids {
            active.remove(id);
        }
    }
    {
        let mut teams = state.active_teams.lock().await;
        for id in &ids {
            teams.remove(id);
        }
    }
    for outcome in &outcomes {
        task_history::append(&outcome.task)?;
    }
    Ok(outcomes)
}

#[tauri::command]
async fn analyze_screenshot(
    state: State<'_, AppState>,
    prompt: String,
    image_data_url: String,
) -> Result<String, String> {
    if image_data_url.len() > 14_000_000
        || !(image_data_url.starts_with("data:image/png;base64,")
            || image_data_url.starts_with("data:image/jpeg;base64,")
            || image_data_url.starts_with("data:image/webp;base64,"))
    {
        return Err("Choose a PNG, JPEG or WebP image up to 10 MB".into());
    }
    if prompt.trim().is_empty() {
        return Err("Enter an analysis prompt".into());
    }
    let runtime = state
        .runtime
        .lock()
        .await
        .clone()
        .ok_or("Configure an AI provider first")?;
    runtime.analyze_image(prompt, image_data_url).await
}

#[derive(Deserialize)]
struct WorkflowInput {
    id: String,
    role: String,
    instruction: String,
    #[serde(default)]
    depends_on: Vec<String>,
}

#[tauri::command]
async fn run_agent_workflow(
    state: State<'_, AppState>,
    members: Vec<WorkflowInput>,
    memory_ids: Option<Vec<String>>,
    synthesize: bool,
) -> Result<openagent_agent_runtime::WorkflowReport, String> {
    if members
        .iter()
        .any(|m| m.role.trim().is_empty() || m.instruction.trim().is_empty())
    {
        return Err("Each workflow member needs a role and instruction".into());
    }
    let context = memory::selected_context(memory_ids.as_deref().unwrap_or_default())?;
    let assignments: Vec<_> = members
        .into_iter()
        .map(|m| openagent_agent_runtime::WorkflowAssignment {
            id: m.id,
            role: m.role,
            task: TaskRecord::new(m.instruction),
            depends_on: m.depends_on,
            context: context.clone(),
        })
        .collect();
    openagent_agent_runtime::workflow_layers(&assignments)?;
    let runtime = state
        .runtime
        .lock()
        .await
        .clone()
        .ok_or("Configure an AI provider first")?;
    let synthesis =
        synthesize.then(|| TaskRecord::new("Synthesize the completed workflow results"));
    let mut ids: Vec<String> = assignments
        .iter()
        .map(|a| a.task.id.0.to_string())
        .collect();
    if let Some(task) = &synthesis {
        ids.push(task.id.0.to_string());
    }
    for a in &assignments {
        task_history::append(&a.task)?;
    }
    if let Some(task) = &synthesis {
        task_history::append(task)?;
    }
    let cancelled = Arc::new(AtomicBool::new(false));
    {
        let mut active = state.active_tasks.lock().await;
        for id in &ids {
            active.insert(id.clone(), cancelled.clone());
        }
    }
    state.active_teams.lock().await.extend(ids.iter().cloned());
    let report =
        openagent_agent_runtime::run_workflow(runtime, assignments, synthesis, cancelled).await;
    {
        let mut active = state.active_tasks.lock().await;
        for id in &ids {
            active.remove(id);
        }
    }
    {
        let mut teams = state.active_teams.lock().await;
        for id in &ids {
            teams.remove(id);
        }
    }
    let report = report?;
    for outcome in &report.outcomes {
        task_history::append(&outcome.task)?;
    }
    if let Some(task) = &report.synthesis {
        task_history::append(task)?;
    }
    Ok(report)
}

#[tauri::command]
async fn mcp_profile_warnings(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    Ok(state.mcp_warnings.lock().await.clone())
}

#[derive(Serialize)]
struct ActivitySnapshot {
    task_ids: Vec<String>,
    team_ids: Vec<String>,
}

#[tauri::command]
async fn activity_snapshot(state: State<'_, AppState>) -> Result<ActivitySnapshot, String> {
    let mut task_ids: Vec<_> = state.active_tasks.lock().await.keys().cloned().collect();
    let mut team_ids: Vec<_> = state.active_teams.lock().await.iter().cloned().collect();
    task_ids.sort();
    team_ids.sort();
    Ok(ActivitySnapshot { task_ids, team_ids })
}

#[tauri::command]
async fn checkpoint_status(
    state: State<'_, AppState>,
    task_id: String,
) -> Result<openagent_agent_runtime::CheckpointInfo, String> {
    let runtime = state
        .runtime
        .lock()
        .await
        .clone()
        .ok_or("No active runtime")?;
    runtime.checkpoint_info(&task_id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn reconcile_checkpoint(
    state: State<'_, AppState>,
    task_id: String,
    resolution: String,
    observation: Option<String>,
) -> Result<TaskRecord, String> {
    let runtime = state
        .runtime
        .lock()
        .await
        .clone()
        .ok_or("No active runtime")?;
    let active = state.active_tasks.lock().await;
    if active.contains_key(&task_id) {
        return Err("Task is already running".into());
    }
    let task = runtime
        .reconcile_checkpoint(&task_id, &resolution, observation)
        .map_err(|e| e.to_string())?;
    task_history::append(&task)?;
    Ok(task)
}

fn main() {
    let _instance_lock = match instance::acquire() {
        Ok(lock) => lock,
        Err(error) => {
            eprintln!("Cannot start application: {error}");
            return;
        }
    };
    if let Err(error) = task_history::recover_interrupted() {
        eprintln!("Task history recovery failed: {error}");
    }
    tauri::Builder::default()
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            configure_provider,
            forget_provider_credential,
            provider_status,
            run_agent_task,
            resolve_approval,
            pending_approvals,
            task_history_list,
            cancel_task,
            activity_snapshot,
            mcp_profile_warnings,
            checkpoint_status,
            reconcile_checkpoint,
            memory_list,
            memory_add,
            mcp_inspect,
            mcp_discover_http,
            mcp_profiles_list,
            mcp_profile_add,
            mcp_call_http,
            resume_checkpoint,
            analyze_screenshot,
            run_agent_workflow,
            run_agent_team
        ])
        .run(tauri::generate_context!())
        .expect("OpenAgent OS desktop application failed to start");
}
