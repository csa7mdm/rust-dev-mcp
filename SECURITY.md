# Security Policy

## Supported Versions

| Version | Supported |
| --- | --- |
| `0.1.x` | Yes |

## Security Posture

- `#![forbid(unsafe_code)]` enforced at the crate root.
- `0` external runtime crate dependencies (`std` only) to eliminate transitive supply-chain risk.
- Argument validation prevents CLI flag injection when invoking `cargo check`.
- Bounded MCP stdio frame limit (`4 MiB`) and JSON nesting depth limit (`64`).

## Reporting a Vulnerability

Please report security vulnerabilities privately via GitHub Security Advisories:

- Advisory URL: https://github.com/csa7mdm/rust-dev-mcp/security/advisories/new
- Direct email: mailto:ahmed@maqam.dev

### Response SLA

- Initial acknowledgement: within 48 hours.
- Triage and remediation plan: within 5 business days.
- Coordinated public disclosure: after a patched release is published on crates.io.
