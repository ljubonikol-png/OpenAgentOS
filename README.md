# OpenAgent OS

Universal, model-agnostic computer-use agent for Windows, designed as an open-source product that users control.

## Product contract

OpenAgent OS is an execution platform, not an AI model and not an AI subscription. Users connect a compatible model/provider or a local model. The platform exposes a dynamically extensible set of computer capabilities, executes approved actions, returns observations to the model, and supports iterative task completion.

The application itself will not impose artificial command, session, or task-count quotas. Actual limits imposed by an external model provider, operating system, hardware, network, or user policy remain outside the application's control and must be reported transparently.

## Development status

Early architecture and workspace bootstrap. Not yet a usable desktop product. See `docs/ROADMAP.md` and `docs/ARCHITECTURE.md`.

## Planned components

- `agent-core`: shared types, task state, observations, execution outcomes.
- `agent-runtime`: model/tool orchestration and durable task loop.
- `tool-api`: stable capability contract and tool metadata.
- `tool-host`: Windows-native tool execution and extension hosting.
- `model-providers`: provider adapters and local model connectors.
- `policy-engine`: user-defined permissions, approvals, and audit decisions.
- `apps/desktop`: desktop shell and user interface (Tauri planned).
- `extensions`: independently installable capability packs.

## Non-goals

- No mandatory hosted API proxy.
- No mandatory paid model subscription.
- No artificial per-command or per-session quotas imposed by OpenAgent OS.
- No claim that every imaginable operation is technically possible; capabilities depend on OS, hardware, installed software, permissions, and model competence.

## License

License selection is pending. The project will not be distributed until the license, dependency licenses, security model, and release process are reviewed.
