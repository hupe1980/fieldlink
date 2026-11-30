# Security

fieldlink is experimental and not released for production use. Please report a
vulnerability privately through GitHub's
[security advisories](https://github.com/hupe1980/fieldlink/security/advisories/new),
not in an issue. You get an answer within a week.

## What the service relies on

- **People** hold links (firms, Monteure) or a static token (the coordinator), each
  stored as a digest. **Client systems** present an access token of the operator's
  identity provider, verified against its published keys; production accepts no
  static secret from a machine.
- **Webhooks** are signed per Standard Webhooks; a receiver's address must be public
  unless the operator allows it.
- **Bundles and statements** are signed with the deployment's Ed25519 key and verify
  offline.
- **Events** carry no address, name, serial, reading or text a person wrote, and
  every envelope states its data classification.
- **Agents** read through `POST /mcp`, whose tools only read; the service does not
  start with a tool of undeclared level.
- The domain crate forbids `unsafe`; `cargo deny` checks advisories, licences and
  sources in `just ci`; the image builds from digest-pinned bases as a non-root user.

TLS ends at a proxy in front of the service; a request marked as plain HTTP is refused.
