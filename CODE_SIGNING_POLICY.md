# Code signing policy

**Status:** releases up to 0.2.0 are not code-signed. The project is preparing an application to SignPath Foundation. Once it is accepted, this applies to signed releases:

> Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

## Team roles

| Role | Member |
|---|---|
| Author | [ljubonikol-png](https://github.com/ljubonikol-png) |
| Reviewer | [ljubonikol-png](https://github.com/ljubonikol-png) |
| Approver | [ljubonikol-png](https://github.com/ljubonikol-png) |

Changes from anyone else are reviewed before they are merged. Every signing request is approved by hand.

## What is signed

Only files built from the source code in this repository: `openagent-mcp.exe` and its installers.

## Privacy

This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it. Tool results go to the AI client the user connects, and that client's privacy policy applies to them.

## System changes and removal

The installer writes to `%LOCALAPPDATA%\Programs\OpenAgentMCP`, adds an uninstall entry, and adds the server to the configuration of Claude Desktop (after asking) or Codex, keeping a backup. To remove it, use Windows Settings > Apps > OpenAgent MCP.
