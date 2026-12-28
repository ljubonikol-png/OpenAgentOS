# Development Roadmap

## Phase 0 — Workspace and contracts
- [x] Create isolated project under `D:\OpenAgentOS`.
- [x] Define product requirements and architecture.
- [ ] Establish Rust workspace and compile baseline.
- [ ] Define provider-neutral tool and event contracts.

## Phase 1 — Agent runtime
- [ ] Tool registry and schema validation.
- [ ] Model adapter trait and provider capability negotiation.
- [ ] Tool-call execution loop.
- [ ] Cancellation, timeout, checkpoint, resume, and audit trail.
- [ ] Deterministic runtime tests with mock model and mock tools.

## Phase 2 — Windows execution engine
- [ ] PowerShell and process tools.
- [ ] Filesystem tools with policy scopes.
- [ ] Window enumeration and focus.
- [ ] Windows UI Automation and accessibility tree.
- [ ] Screenshot, mouse, keyboard, clipboard.
- [ ] Service, registry, task scheduler, and system configuration tools.
- [ ] Browser automation adapter.

## Phase 3 — Model connectivity
- [ ] OpenAI-compatible API adapter.
- [ ] Anthropic adapter.
- [ ] Gemini adapter.
- [ ] Ollama and OpenAI-compatible local endpoints.
- [ ] Generic custom endpoint configuration.
- [ ] Streaming and tool-call compatibility tests.

## Phase 4 — Desktop application
- [ ] Tauri desktop shell.
- [ ] Model/provider setup and secure credential storage.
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
- [ ] Reproducible build and installer.
- [ ] Public release only after owner approval.

## Current hardware baseline

- Windows 11 Pro Insider Preview, build 26320, x64.
- Intel Core i5-7500T, 4 cores / 4 threads.
- 15.6 GB RAM.
- Intel HD Graphics 630, 1 GB reported shared/dedicated adapter memory.
- D: volume NTFS, approximately 488 GB free at initial inspection.

This hardware is suitable for developing and testing the orchestration/runtime and small local models. It is not a suitable target for assuming high-performance large local LLM inference; cloud and remote model adapters remain necessary options.

## Scope control

The project remains on D: until the owner explicitly approves distribution or another location. No release, upload, publication, or external deployment is authorized by this roadmap alone.
