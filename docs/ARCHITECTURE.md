# Architecture

## Core design

OpenAgent OS is a local-first execution runtime with a replaceable model layer and extensible tool layer.

`Desktop UI -> Agent Runtime -> Model Adapter <-> Tool Registry -> Policy Engine -> Tool Host -> OS / Applications`

Observations flow back from the tool host to the runtime and then to the model. The runtime maintains task state, checkpoints, cancellation, retry classification, and audit events.

## Architectural boundaries

### Model adapter

Normalizes provider-specific chat, streaming, tool-call, and error formats into a provider-neutral protocol. Provider adapters own authentication and capability negotiation. The platform does not bypass provider terms, quotas, or access controls.

### Agent runtime

Owns the execution loop. It must never assume a tool call succeeded merely because the model requested it. Each call is validated, authorized, executed, and observed before its result is returned to the model.

### Tool API

Defines stable tool identifiers, JSON schemas, capability tags, risk classes, timeout behavior, cancellation behavior, and result envelopes. Tool definitions are discoverable dynamically.

### Policy engine

Evaluates the user's local policy before execution. Policies support allow, deny, ask, and scoped grants. Policy decisions are independent of model output. Model-generated text cannot modify policy or grant itself permissions.

### Tool host

Executes tools in the appropriate Windows context. Prefer native APIs and accessibility interfaces over brittle screen-coordinate automation; use visual control as a fallback. Extensions run with declared capabilities and least privilege where feasible.

### Desktop application

Provides model configuration, task chat, capability inventory, permission management, live execution trace, logs, checkpoints, and emergency stop.

## Execution lifecycle

1. Receive user task and active policy snapshot.
2. Send task and available tool schemas to selected model.
3. Validate each proposed tool call against schema and policy.
4. Request user approval when policy requires it.
5. Execute through tool host with cancellation and timeout support.
6. Capture structured result and relevant observations.
7. Append audit event and checkpoint.
8. Return observation to model; continue until completion or blocker.

## Security model

The agent is powerful by design, so the system must be explicit rather than pretending unrestricted execution is safe. User-configured permissions govern access. High-impact actions (deletion, credential access, external publication, payments, security changes, administrator operations) must be separately configurable. The user can choose unattended grants, but the UI must clearly disclose the scope and consequences. The agent cannot silently widen its own access.

## Reliability

- Idempotency keys for retryable operations.
- Structured errors: invalid request, denied, unavailable, timeout, partial, failed, succeeded.
- Durable checkpoints for long-running tasks.
- Recovery after app or machine restart.
- Per-tool timeout and cancellation; no global artificial task-count quota.
- Resource controls configurable by the user.

## Initial implementation strategy

Build and test the provider-neutral contracts and execution loop first, then add Windows-native tools in capability packs, then desktop UI, then provider integrations and packaging. Keep each subsystem independently testable.
