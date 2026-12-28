# Product Requirements

## Vision

Create a general-purpose, model-agnostic computer agent that can translate a user's natural-language request, as interpreted by a connected AI model, into observable and verifiable actions on the user's own computer.

## User-facing contract

1. User selects a model/provider or configures a local model.
2. User gives the model a task in a conversational interface.
3. The model can discover and invoke capabilities exposed by OpenAgent OS.
4. The runtime executes actions according to the user's policy and OS permissions.
5. Results, errors, screenshots, command output, and state changes are returned to the model.
6. The model can reason over observations and continue until completion, an explicit stop, a policy denial, or a genuine blocker.
7. The user can inspect the task trace and revoke permissions at any time.

## Required capability domains

- Desktop: screenshots, window enumeration/focus, mouse, keyboard, clipboard, accessibility/UI Automation.
- Operating system: shell/PowerShell, process and service management, environment, registry, scheduled tasks, system settings.
- Files: read, write, search, move, copy, archive, metadata, file watchers.
- Browser: browser profiles/sessions with explicit user authorization, navigation, DOM/accessibility, downloads/uploads, form interaction.
- Development: Git, IDE integration, build/test/debug, package managers, local servers, containers where installed.
- Network and APIs: HTTP clients, WebSocket, local network diagnostics, user-configured API integrations.
- Data: SQLite and other local databases through explicit connectors.
- Extensibility: tools can be added at runtime through documented plugin contracts; tool schemas are discoverable by models.

## Functional requirements

- Provider-neutral model interface; adapters must not be hardwired to one vendor.
- Support tool/function calling where the provider supports it; provide a documented compatibility adapter for text-only models.
- Tool discovery and schema publication at runtime.
- Multi-step task loop with bounded per-action execution time, cancellation, checkpoints, retry classification, and resumability.
- Streaming events and live task status.
- Durable task history and structured audit log.
- User-configurable policies at tool, operation, path, process, domain, and privilege levels.
- Separate read-only, reversible-write, destructive, network, credential, and administrator-level action classes.
- No application-imposed command-count, token-count, or session-count quotas. Resource safeguards are configurable by the user and are not represented as vendor quotas.
- Provider limits, local context limits, hardware limits, OS access failures, and policy denials must be surfaced accurately.
- Secure secret storage using OS credential facilities; secrets must never be written to logs.
- Offline-capable local runtime and local-model support.
- Portable installation and clean uninstall; no telemetry by default.

## Quality requirements

- Windows 11 x64 is the initial target; architecture should not prevent later macOS/Linux ports.
- Fail closed on unknown or malformed tool calls.
- Every mutating operation must produce an auditable result.
- The UI must distinguish model intent, planned action, actual execution, and observed result.
- No hidden execution, persistence, data transfer, or privilege escalation.
- Automated tests for policy enforcement, tool schemas, provider adapters, task recovery, and Windows integration.

## Acceptance definition

The product is not considered complete because a demo works. Completion requires a published capability matrix, passing automated tests, installation/uninstallation tests on clean Windows profiles, permission-boundary tests, recovery tests, and end-to-end scenarios covering all supported capability domains.
