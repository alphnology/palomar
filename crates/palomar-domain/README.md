# palomar-domain

Synchronous resource values, validation, and lifecycle rules for Palomar. The server
depends on this crate; this crate does not depend on the server, HTTP, Tokio, UI,
or filesystem access.

- `accounts` / `sessions`: ownership and simulator identity values.
- `validation`: normalized names/identities and typed validation failures.
- `phone`: private lifecycle state, commands, explicit time, and redacted PINs.
- `messages`: monotonic status transitions and delivery failure values.
- `templates`: definitions and typed text-component/example validation.

Run from the repository root:

```sh
cargo test -p palomar-domain
cargo clippy -p palomar-domain --all-targets -- -D warnings
```

Callers own IDs, locks, atomic commits, scheduling, persistence, events, and protocol
error mapping. Public serialization excludes PINs; explicit PIN access is reserved
for the application's private checkpoint writer. See
[the extraction plan](../../docs/plans/domain-workspace.md) for remaining boundaries.
