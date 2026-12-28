# Development Roadmap

## Phase 0 — Workspace and contracts
- [x] Create isolated project under `D:\OpenAgentOS`.
- [x] Define product requirements and architecture.
- [x] Establish Rust workspace and compile baseline.
- [x] Define provider-neutral tool and event contracts.
- [x] Add originality and provenance policy.

## Phase 1 — Agent runtime
- [x] Tool registry and descriptor discovery.
- [x] Model adapter trait and capability negotiation contract.
- [x] Initial tool-call execution loop with policy evaluation.
- [x] Cancellation checks between model turns and tool calls.
- [ ] Durable task checkpoints, approval continuation, and resume.
- [ ] Full JSON Schema validation for tool inputs.
- [ ] Structured audit event persistence.
- [x] Deterministic runtime test with mock model and mock tool.
- [x] Preserve assistant tool-call envelopes and tool-result correlation IDs.

## Phase 2 — Windows execution engine
- [x] PowerShell command execution with timeout and captured output.
- [x] UTF-8 file read tool.
- [x] Directory listing tool.
- [x] UTF-8 file write tool.
- [x] Process enumeration with live Windows integration test.
- [x] Start executable directly with argv (no shell interpolation).
- [x] Terminate process tree by PID (approval required by default policy).
- [ ] Process lifecycle integration tests for start/inspect/terminate.
- [ ] Window enumeration and focus.
- [ ] Windows UI Automation and accessibility tree.
- [ ] Screenshot, mouse, keyboard, clipboard.
- [ ] Service, registry, scheduled-task, and system configuration tools.
- [ ] Browser automation adapter.
- [ ] Fine-grained path, process, domain, and privilege policy scopes.

## Phase 3 — Model connectivity
- [x] OpenAI-compatible chat-completions adapter.
- [x] Provider-neutral message, tool-call, and tool-result structures.
- [x] Tool schema mapping and tool-call argument parsing.
- [x] HTTPS enforcement for remote endpoints; HTTP permitted only for loopback local inference.
- [ ] End-to-end HTTP adapter test against a local mock endpoint.
- [ ] Anthropic native adapter.
- [ ] Gemini native adapter.
- [ ] Ollama model discovery and compatibility tests.
- [x] Generic custom endpoint configuration UI (single OpenAI-compatible endpoint; multi-profile management remains pending).
- [ ] Streaming and provider-specific tool-call compatibility tests.
- [ ] Secure credential storage using OS credential vault (credentials are session-memory only in this build).

## Phase 4 — Desktop application
- [ ] Tauri desktop shell.
- [ ] Provider setup and secure credential storage.
- [ ] Task chat and live execution timeline.
- [ ] Capability browser and permission editor.
- [ ] Task history, checkpoints, logs, and emergency stop.

## Phase 5 — Extensibility and reliability
- [ ] Extension SDK and manifest.
- [ ] Dynamic tool discovery and loading.
- [ ] Sandboxed extension mode where technically available.
- [ ] Crash recovery and background task service.
- [ ] Update mechanism and signed release pipeline.

## Phase 6 — Verification and distribution
- [ ] Threat model and security review.
- [ ] Full Windows 11 clean-install test matrix.
- [ ] End-to-end acceptance suite.
- [ ] Dependency/license inventory and SBOM.
- [ ] Patent/FTO and trademark clearance appropriate to distribution jurisdictions.
- [ ] Reproducible build and installer.
- [ ] Public release only after owner approval.

## Current hardware baseline

- Windows 11 x64.
- Intel Core i5-7500T, 4 cores / 4 threads.
- Approximately 16 GB RAM.
- Intel HD Graphics 630.

This hardware is suitable for developing and testing the orchestration/runtime and small local models. It is not a suitable target for assuming high-performance large local LLM inference; cloud and remote model adapters remain necessary options.

## Scope control

The project remains on D: until the owner explicitly approves distribution or another location. No release, upload, publication, or external deployment is authorized by this roadmap alone.
