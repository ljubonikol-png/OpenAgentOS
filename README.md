# OpenAgent OS

Universal, model-agnostic computer-use agent for Windows, designed as an independently developed open-source product that users control.

## Product contract

Users connect a compatible model/provider or a local model. The platform exposes a dynamically extensible set of computer capabilities, executes approved actions, returns observations to the model, and supports iterative task completion.

The application itself will not impose artificial command, session, or task-count quotas. Actual limits imposed by an external model provider, operating system, hardware, network, or user policy remain outside the application's control and must be reported transparently.

## Development status

Early implementation. The current Windows tool host includes PowerShell execution, UTF-8 file read/write, and directory listing. These are foundational components, not a complete desktop agent. See `docs/ROADMAP.md`, `docs/ARCHITECTURE.md`, and `docs/ORIGINALITY_AND_PROVENANCE.md`.

## Workspace

- `agent-core`: shared types, task state, observations, execution outcomes.
- `agent-runtime`: model/tool orchestration and task loop.
- `tool-api`: stable capability contract and tool metadata.
- `tool-host`: Windows-native tool execution and extension hosting.
- `model-providers`: provider adapters and local model connectors.
- `policy-engine`: user-defined permissions, approvals, and audit decisions.
- `apps/desktop`: planned desktop shell.
- `extensions`: planned independently installable capability packs.

## Non-goals

- No mandatory hosted API proxy.
- No mandatory paid model subscription.
- No artificial per-command or per-session quotas imposed by OpenAgent OS.
- No claim that every imaginable operation is technically possible; capabilities depend on OS, hardware, installed software, permissions, and model competence.

## License

The initial workspace is marked MIT, but final project licensing is pending dependency, provenance, and legal review. No public distribution until the release gates are complete.
