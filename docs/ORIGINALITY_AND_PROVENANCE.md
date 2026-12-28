# Originality, Provenance, and IP Hygiene

## Development method

This repository is developed independently. Existing products may be examined only to understand publicly documented problem domains, interoperability standards, and user expectations. Their source code, proprietary assets, distinctive UI layouts, documentation text, and non-public implementation details are not copied into this project.

## Allowed engineering inputs

- Public standards and specifications (for example HTTP, JSON Schema, OAuth 2.0, OpenAPI, MCP specifications, Windows documented APIs, and provider-published API documentation), subject to their terms.
- Independently authored algorithms and implementations.
- Third-party dependencies whose exact version, source, license, and notices are recorded and whose license is compatible with the selected project license and distribution model.
- Public research papers and patents for technical understanding, with separate patent-risk review before release where warranted.

## Required provenance for every external component

Maintain an inventory containing package name, version, source URL, copyright holder, SPDX license identifier, transitive dependencies, modifications, required notices, and reason for inclusion. No source file from another agent product is to be copied into this repository.

## Clean implementation rules

1. Write original source files from documented requirements and public API contracts.
2. Do not copy distinctive product UI, branding, names, icons, text, or interaction flows.
3. Keep commit history and design records describing implementation decisions.
4. Preserve upstream license and copyright notices for dependencies.
5. Run automated license and dependency inventory before every public build.
6. Search proposed product names for trademark conflicts before public branding.
7. Conduct jurisdiction-appropriate patent and freedom-to-operate review before commercial or public distribution. Independent development alone does not guarantee freedom from patent claims.

## Current project status

The initial source in this repository was authored for this project. Rust dependencies are fetched from their public package registry and remain subject to their own licenses. A complete SBOM, dependency-license report, trademark clearance, and patent/FTO review have not yet been completed.

## Release gate

No public release is permitted until the owner approves it and the provenance inventory, notices, SBOM, license compatibility review, security review, and name clearance are complete.
