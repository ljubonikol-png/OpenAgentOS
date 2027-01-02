# Security policy

## Supported versions

Only the latest OpenAgent MCP release gets security fixes.

## Report a vulnerability

Open a [GitHub issue](https://github.com/ljubonikol-png/OpenAgentOS/issues/new) that says you found a security problem and asks for a private contact. Do not put details or exploit code in the public issue.

## What the server does and does not protect

- It acts with the rights of your Windows account. It does not limit folders, commands or programs itself.
- Approval of each action is the job of the AI client. An AI client that runs without approvals can do anything your account can.
- The HTTP mode listens only on `127.0.0.1`, requires a bearer token of at least 32 characters and rejects requests that carry an `Origin` header.
- Prompt injection through web pages, files or screen content is a known risk of any tool like this one.

An AI client running a command you approved, or one you let it run without approval, is expected behavior and not a vulnerability.

## Dependencies

The release is checked against the [RustSec advisory database](https://rustsec.org). Its components are listed in `sbom/`.
