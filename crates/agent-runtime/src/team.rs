use crate::{AgentRuntime, RuntimeError};
use openagent_core::{TaskRecord, TaskStatus};
use serde::{Deserialize, Serialize};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamAssignment {
    pub role: String,
    pub task: TaskRecord,
    pub context: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct TeamOutcome {
    pub task: TaskRecord,
    pub error: Option<String>,
}

pub async fn run_team(
    runtime: Arc<AgentRuntime>,
    assignments: Vec<TeamAssignment>,
    cancelled: Arc<AtomicBool>,
) -> Vec<TeamOutcome> {
    let mut handles = Vec::with_capacity(assignments.len());
    for assignment in assignments {
        let runtime = runtime.clone();
        let flag = cancelled.clone();
        let fallback = assignment.task.clone();
        let handle = tokio::spawn(async move {
            let context = match assignment.context {
                Some(context) => format!("Agent role: {}\n\n{}", assignment.role, context),
                None => format!("Agent role: {}", assignment.role),
            };
            runtime
                .run_task_with_context(assignment.task, Some(context), || {
                    flag.load(Ordering::Relaxed)
                })
                .await
        });
        handles.push((fallback, handle));
    }
    let mut outcomes = Vec::with_capacity(handles.len());
    for (mut task, handle) in handles {
        let error = match handle.await {
            Ok(Ok(result)) => {
                outcomes.push(TeamOutcome {
                    task: result,
                    error: None,
                });
                continue;
            }
            Ok(Err(RuntimeError::Cancelled)) => {
                task.status = TaskStatus::Cancelled;
                None
            }
            Ok(Err(error)) => {
                task.status = TaskStatus::Failed;
                Some(error.to_string())
            }
            Err(error) => {
                task.status = TaskStatus::Failed;
                Some(error.to_string())
            }
        };
        if let Some(message) = &error {
            task.result = Some(message.clone());
        }
        task.touch();
        outcomes.push(TeamOutcome { task, error });
    }
    outcomes
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowAssignment {
    pub id: String,
    pub role: String,
    pub task: TaskRecord,
    pub depends_on: Vec<String>,
    pub context: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct WorkflowOutcome {
    pub id: String,
    pub task: TaskRecord,
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct WorkflowReport {
    pub outcomes: Vec<WorkflowOutcome>,
    pub synthesis: Option<TaskRecord>,
}

pub fn workflow_layers(assignments: &[WorkflowAssignment]) -> Result<Vec<Vec<usize>>, String> {
    use std::collections::{HashMap, HashSet};
    if assignments.is_empty() {
        return Err("Workflow requires at least one assignment".into());
    }
    let mut indices = HashMap::new();
    for (i, assignment) in assignments.iter().enumerate() {
        if assignment.id.trim().is_empty() || indices.insert(assignment.id.as_str(), i).is_some() {
            return Err("Workflow IDs must be nonempty and unique".into());
        }
    }
    for assignment in assignments {
        let mut seen = HashSet::new();
        for dependency in &assignment.depends_on {
            if !indices.contains_key(dependency.as_str()) || !seen.insert(dependency) {
                return Err(format!(
                    "Invalid dependency {dependency} for {}",
                    assignment.id
                ));
            }
        }
    }
    let mut done = HashSet::new();
    let mut layers = Vec::new();
    while done.len() < assignments.len() {
        let layer: Vec<_> = assignments
            .iter()
            .enumerate()
            .filter(|(i, a)| {
                !done.contains(i)
                    && a.depends_on
                        .iter()
                        .all(|d| done.contains(&indices[d.as_str()]))
            })
            .map(|(i, _)| i)
            .collect();
        if layer.is_empty() {
            return Err("Workflow contains a dependency cycle".into());
        }
        done.extend(layer.iter().copied());
        layers.push(layer);
    }
    Ok(layers)
}

pub async fn run_workflow(
    runtime: Arc<AgentRuntime>,
    assignments: Vec<WorkflowAssignment>,
    synthesis: Option<TaskRecord>,
    cancelled: Arc<AtomicBool>,
) -> Result<WorkflowReport, String> {
    use std::collections::HashMap;
    let layers = workflow_layers(&assignments)?;
    let mut outcomes: HashMap<String, WorkflowOutcome> = HashMap::new();
    for layer in layers {
        let mut runnable = Vec::new();
        let mut ids = Vec::new();
        for index in layer {
            let a = &assignments[index];
            let blocked = a
                .depends_on
                .iter()
                .find(|d| outcomes[*d].task.status != TaskStatus::Completed);
            if cancelled.load(Ordering::Relaxed) || blocked.is_some() {
                let mut task = a.task.clone();
                let error = if cancelled.load(Ordering::Relaxed) {
                    task.status = TaskStatus::Cancelled;
                    "Workflow cancelled".to_string()
                } else {
                    task.status = TaskStatus::Blocked;
                    format!("Dependency {} did not complete", blocked.unwrap())
                };
                task.result = Some(error.clone());
                task.touch();
                outcomes.insert(
                    a.id.clone(),
                    WorkflowOutcome {
                        id: a.id.clone(),
                        task,
                        error: Some(error),
                    },
                );
                continue;
            }
            let mut context = a.context.clone().unwrap_or_default();
            for dependency in &a.depends_on {
                let result = outcomes[dependency].task.result.as_deref().unwrap_or("");
                context.push_str(&format!("\nResult of {dependency}:\n{result}\n"));
            }
            ids.push(a.id.clone());
            runnable.push(TeamAssignment {
                role: a.role.clone(),
                task: a.task.clone(),
                context: Some(context),
            });
        }
        let results = run_team(runtime.clone(), runnable, cancelled.clone()).await;
        for (id, result) in ids.into_iter().zip(results) {
            outcomes.insert(
                id.clone(),
                WorkflowOutcome {
                    id,
                    task: result.task,
                    error: result.error,
                },
            );
        }
    }
    let ordered: Vec<_> = assignments
        .iter()
        .map(|a| outcomes.remove(&a.id).unwrap())
        .collect();
    let synthesis = if let Some(mut task) = synthesis {
        if cancelled.load(Ordering::Relaxed)
            || ordered
                .iter()
                .any(|o| o.task.status != TaskStatus::Completed)
        {
            task.status = if cancelled.load(Ordering::Relaxed) {
                TaskStatus::Cancelled
            } else {
                TaskStatus::Blocked
            };
            task.result = Some("Synthesis requires all assignments to complete".into());
            task.touch();
            Some(task)
        } else {
            let context = ordered
                .iter()
                .map(|o| {
                    format!(
                        "Result of {}:\n{}",
                        o.id,
                        o.task.result.as_deref().unwrap_or("")
                    )
                })
                .collect::<Vec<_>>()
                .join("\n\n");
            let mut result = run_team(
                runtime,
                vec![TeamAssignment {
                    role: "Synthesizer".into(),
                    task,
                    context: Some(context),
                }],
                cancelled,
            )
            .await;
            Some(result.remove(0).task)
        }
    } else {
        None
    };
    Ok(WorkflowReport {
        outcomes: ordered,
        synthesis,
    })
}

#[cfg(test)]
mod workflow_tests {
    use super::*;

    fn assignment(id: &str, dependencies: &[&str]) -> WorkflowAssignment {
        WorkflowAssignment {
            id: id.into(),
            role: "test".into(),
            task: TaskRecord::new("test"),
            depends_on: dependencies.iter().map(|s| (*s).into()).collect(),
            context: None,
        }
    }

    #[test]
    fn layers_preserve_dependencies_and_parallelism() {
        let assignments = vec![
            assignment("c", &["a", "b"]),
            assignment("a", &[]),
            assignment("b", &[]),
        ];
        assert_eq!(
            workflow_layers(&assignments).unwrap(),
            vec![vec![1, 2], vec![0]]
        );
    }

    #[test]
    fn rejects_cycles_and_unknown_dependencies() {
        assert!(workflow_layers(&[assignment("a", &["b"]), assignment("b", &["a"])]).is_err());
        assert!(workflow_layers(&[assignment("a", &["missing"])]).is_err());
    }

    #[test]
    fn rejects_duplicate_ids_and_dependencies() {
        assert!(workflow_layers(&[assignment("a", &[]), assignment("a", &[])]).is_err());
        assert!(workflow_layers(&[assignment("a", &[]), assignment("b", &["a", "a"])]).is_err());
    }
}
