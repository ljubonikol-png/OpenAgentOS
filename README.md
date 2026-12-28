# OpenAgent OS

Universal, model-agnostic computer-use agent for Windows, developed as an independent project with user-controlled capabilities and policy.

## Product contract

Users connect a compatible model/provider or a local model. The platform exposes a dynamically extensible set of computer capabilities, executes approved actions, returns observations to the model, and supports iterative task completion.

OpenAgent OS will not impose artificial command, session, or task-count quotas. External model-provider limits, operating-system permissions, hardware, network availability, and user-defined policy remain external constraints and must be reported transparently.

## Current implementation

- Rust workspace with six crates.
- Provider-neutral model and tool contracts.
- OpenAI-compatible chat-completions adapter with tool calling.
- HTTPS remote endpoints; HTTP only for loopback local inference endpoints.
- Agent loop with correlated tool calls and tool results.
- User policy engine with allow/deny/approval decisions.
- Windows PowerShell execution, file read/write, directory listing.
- Windows process listing, direct process start, and process-tree termination tools.
- Local Git history and provenance documentation.

This is still an engineering build, not a complete end-user desktop application. The Tauri GUI, durable approval/resume flow, secure credential vault, visual automation, browser control, and release packaging remain in development. See `docs/ROADMAP.md` and `docs/ARCHITECTURE.md`.

## Workspace

- `agent-core`: shared types, task state, observations, execution outcomes.
- `agent-runtime`: model/tool orchestration and task loop.
- `tool-api`: stable capability contract and tool metadata.
- `tool-host`: Windows-native tool execution and extension hosting.
- `model-providers`: provider adapters and local model connectors.
- `policy-engine`: user-defined permissions, approvals, and audit decisions.
- `apps/desktop`: planned desktop shell.
- `extensions`: planned capability packs.

## License and provenance

The workspace is currently marked MIT, subject to final dependency and provenance review before release. Third-party dependencies retain their own licenses and notices. See `docs/ORIGINALITY_AND_PROVENANCE.md`. No public distribution until release gates are complete.


## Provider connection verification

The desktop shell now distinguishes a configured provider from a verified provider.
When the user selects **Test & configure**, the OpenAI-compatible adapter requests
`GET /models` using the configured endpoint and optional bearer token. A successful
HTTP response marks the endpoint as verified; it does not prove that the selected
model supports tool calling or that a subsequent generation request will succeed.
Some compatible gateways do not expose `/models`; these may remain configured but
unverified. The task runtime remains available after configuration, and provider
errors are surfaced when a task is run.

Provider API keys are currently held in process memory only. Windows Credential
Manager storage and multi-provider profile management are not yet implemented.
Do not place API keys in endpoint URLs, project files, logs, or source control.
