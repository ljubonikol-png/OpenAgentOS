# Provider Manager

`openagent-model-providers::ProviderManager` routes one model request across multiple independently configured provider profiles.

## Routing contract

- The selected primary profile is always attempted first.
- Enabled `FreeOrIncluded` profiles may be used as fallbacks in ascending priority order.
- `PotentiallyBillable` profiles are excluded from fallback unless `allow_billable_fallback` is explicitly enabled by the application owner.
- A billable profile can still be selected as the primary profile; selecting it is an explicit configuration choice.
- Provider profile IDs must be unique and the primary profile must exist and be enabled.
- Credentials are held by each provider adapter and are not part of serializable profile metadata.
- Provider-imposed quotas, rate limits, and terms remain applicable. `FreeOrIncluded` is a local classification supplied by the application owner, not a guarantee about a provider's current commercial terms.

## Current boundary

This manager is an orchestration abstraction in the Rust provider crate. The desktop UI does not yet expose profile CRUD, secure credential-vault storage, or persistent provider configuration. Those are separate integration tasks. The manager does not silently change the user's primary provider or authorize a potentially billable fallback.
