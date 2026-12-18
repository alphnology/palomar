# Configuration

Startup flags and environment variables, which hosts and origins are accepted,
local credentials, and saving state across restarts.

Flags override their corresponding environment variables. Defaults are deterministic.

| Flag | Environment | Default |
|---|---|---|
| `--host` | `PALOMAR_HOST` | `127.0.0.1` |
| `--port` | `PALOMAR_PORT` | `4590` (use `0` for an assigned port) |
| `--manual-time` | `PALOMAR_MANUAL_TIME` | `false` |
| `--manual-time-start` | `PALOMAR_MANUAL_TIME_START` | Startup Unix seconds; requires manual time |
| `--persist` | `PALOMAR_PERSIST` | Disabled |
| `--auth-mode` | `PALOMAR_AUTH_MODE` | `lenient` |
| Environment only | `PALOMAR_TOKEN` | `EMULATOR_TOKEN` |
| Environment only | `PALOMAR_APP_SECRET` | `emulator-app-secret` |
| `--sent-delay-ms` | `PALOMAR_SENT_DELAY_MS` | `100` |
| `--delivered-delay-ms` | `PALOMAR_DELIVERED_DELAY_MS` | `100` |
| `--no-auto-create-sessions` | `PALOMAR_NO_AUTO_CREATE_SESSIONS` | `false` |
| `--enforce-window` | `PALOMAR_ENFORCE_WINDOW` | `false` |
| `--webhook-timeout-ms` | `PALOMAR_WEBHOOK_TIMEOUT_MS` | `3000` |
| `--webhook-max-attempts` | `PALOMAR_WEBHOOK_MAX_ATTEMPTS` | `3` |
| `--webhook-retry-delay-ms` | `PALOMAR_WEBHOOK_RETRY_DELAY_MS` | `500` |
| `--template-review-delay-ms` | `PALOMAR_TEMPLATE_REVIEW_DELAY_MS` | `1000` |
| `--no-auto-review-templates` | `PALOMAR_NO_AUTO_REVIEW_TEMPLATES` | `false` |
| `--media-store-bytes` | `PALOMAR_MEDIA_STORE_BYTES` | `134217728` (128 MiB) |
| `--allow-http-flow-endpoints` | `PALOMAR_ALLOW_HTTP_FLOW_ENDPOINTS` | `false` |
| Environment only | `PALOMAR_PUBLIC_URL` | Listener origin |
| Environment only | `PALOMAR_ALLOWED_ORIGINS` | None |

`lenient` accepts any nonempty nonreserved token without whitespace as an admin.
`strict` accepts the configured admin token and valid issued credentials. Tokens
starting with `palomar_scoped_` always require an active issued credential; this
prefix is reserved and cannot be used for `PALOMAR_TOKEN`. Graph routes accept Bearer authorization or `access_token` in
parameters. An Authorization header takes precedence, then body parameters, then
query parameters. JSON and URL-encoded bodies are supported, up to 1 MiB; media and Flow asset
uploads, and the business encryption key upload, also accept bounded multipart/form-data. Request handlers have a 30-second deadline;
established live streams stay open until disconnect or shutdown.

Emulator controls are unauthenticated local development endpoints. Binding to
`0.0.0.0` exposes them to the network; use the default loopback address for local work.
State is in memory and is recreated on restart. `POST /_palomar/reset` reseeds the
resource database, messages, media files, and captured webhooks, and cancels pending work.
Startup configuration and request diagnostics are retained. Resource IDs are not
reused within a process, including across resets. Message IDs also carry a random
per-process segment (`wamid.palomar.<run>.<counter>`): `<run>` is 128 bits of OS
randomness encoded as 32 hex digits, making collisions across restarts negligibly
likely. Startup fails if the OS cannot supply randomness. Other resource IDs restart
with the seed when persistence is disabled. Existing shorter message IDs remain
valid in checkpoints.

For Rust library callers, `AppState::new(config)` now returns
`Result<AppState, palomar::state::InitError>`; propagate initialization failure.
This changes the constructor's source API. The deterministic `with_clock` and
`with_services` constructors remain available for isolated contract tests.

## Local browser access

Requests require a loopback Host/authority or the exact configured listener/public
origin. `localhost`, loopback IPs (including IPv6), and mapped loopback Docker ports
are accepted. For LAN/proxy names, set `PALOMAR_PUBLIC_URL` to the intended origin;
binding `0.0.0.0` does not allow arbitrary hostnames. When the same instance is reached
under more than one name (a container service name and a LAN hostname, say), list the
others in `PALOMAR_ALLOWED_ORIGINS`, comma-separated (for example
`http://palomar:4590,http://devbox.lan:4590`); media URLs still use the public origin.
An empty `PALOMAR_PUBLIC_URL` or `PALOMAR_ALLOWED_ORIGINS`, as compose's `${VAR:-}`
produces, counts as unset. Forwarded headers are not trusted.
Browser Origin must match a configured origin for the request authority or the
public origin. HTTP and HTTPS may both be configured for the same hostname and
explicit port; their list order does not affect acceptance. Other aliases are not
general cross-origin exceptions. The loopback Vite origin on
HTTP port 5173 is also allowed through the development proxy. Null/hostile origins
and cross-site requests without a trusted Origin are rejected before bodies or SSE.
Read-only top-level page navigations (GET/HEAD with `Sec-Fetch-Mode: navigate` and
`Sec-Fetch-Dest: document`) are allowed, so links to `/portal` or a QR preview from other
sites and local apps open normally; frames and subresources are not. `GET /health` and
`GET /_palomar/health` skip the authority check so probes can use any host name.
CLI/SDK calls can omit browser headers. Local controls remain administrative tools;
this request policy does not turn them into authenticated remote administration.

## WABA-scoped local credentials

Open `/portal/settings` to issue a token, select its WABA, and choose **Read only**
or **Read and write**. Enable strict authentication in runtime settings to require
configured or issued credentials. Lenient mode deliberately retains arbitrary-token
admin access, so callers can bypass scope by using a nonreserved token.

```sh
curl -X POST http://127.0.0.1:4590/_palomar/credentials \
  -H 'Content-Type: application/json' \
  -d '{"name":"SDK client","waba_id":"1000000000000101","access":"read_only"}'
```

Creation returns `data` metadata and an `access_token` exactly once. Copy it into the
client's Bearer header. `GET /_palomar/credentials` returns metadata only;
`DELETE /_palomar/credentials/{id}` revokes a credential. The instance permits
64 active credentials, with validated 1–100-character names. Ownership and access
cannot be edited; revoke and reissue instead. The UI keeps the new token only in
memory until dismissal/navigation and guards against stale metadata responses.

Scoped tokens allow only the selected WABA and its phones, templates, media, and
QR records. Read-only permits supported GET/HEAD requests; read/write also permits
implemented mutations. Shared app, business, and catalog nodes require admin access.
Signed media downloads still require access to their owning phone. Invalid/revoked
tokens return HTTP 401/code 190; scope/access denials return HTTP 403/code 200.
Revocation affects subsequent authorization checks; already authorized work may finish.

Tokens contain 256 bits of OS randomness. Only SHA-256 digests and metadata are kept
server-side; secrets never enter snapshots, SSE, request logs, or checkpoints.
Restart, global reset, and successful checkpoint restore invalidate issued tokens.
Deleting an empty WABA revokes its tokens. Local controls and SSE remain unauthenticated
instance-admin endpoints: these credentials model Graph client access in strict mode,
and do not make the local administration surface suitable for tenant hosting.

## Persistence

By default state is disposable. Enable local checkpoints with:

```sh
mkdir -p local
cargo run -- --persist state.json
```

The parent directory must exist. A checkpoint is written once changes pause for half a
second, at most five seconds after the first unsaved change under steady activity, and
once during graceful shutdown, on a blocking worker with no overlapping writes. Failed
saves retry even without new changes: backoff starts at half a second, doubles up to
five seconds, and resets after success. Shutdown bypasses backoff for a final save. An
idle emulator writes nothing: a manifest identical to the one last written is skipped unless
the file was removed or replaced. Media is verified on the next changed save and on
restore. An OS-managed
`state.json.lock` lease prevents concurrent Palomar processes using the same path;
the file remains after exit but its lock releases automatically, including after a
crash. The version-2 JSON manifest is bounded to 64 MiB. Media lives in the adjacent
`state.json.media/` directory, named by SHA-256 and checked against the configured
media budget. Keep the manifest and this directory together when copying checkpoints.

A crash can lose changes since the last successful checkpoint: usually under a second
after traffic pauses, but up to the five-second scheduling delay plus save time under
continuous traffic. The scheduling delay controls when saving starts; it does not
bound serialization, media verification or filesystem sync time. Lost changes include
allocations after that checkpoint; IDs issued only in that lost interval may be reused after a
process restart. Do not treat checkpoints as a durable production message ledger.
Files are staged, flushed, and renamed before the manifest commits. Obsolete media
is collected after that commit; interrupted staging files can remain after a crash.
Unix files/directories are created with modes 0600/0700. Checkpoints contain private
conversation data, phone PINs, and callback query credentials in plaintext; keep them
outside source control. Public snapshots, logs, and events continue to redact PINs
and callback queries. Graph tokens, signing secrets, and runtime settings are not
persisted; supply startup configuration again on restart.

Missing manifests start with the seed. Corrupt/unsupported manifests, inconsistent
references/counters, missing or corrupt media, and excessive storage fail startup
before serving requests. Restored accepted/sent outbound messages become failed with
local error `131000` (interrupted delivery); no recovery status webhook is fabricated.
Active webhook runs become failed and require explicit redelivery. Delivered/read
history, signed capture bytes, verified callback configuration, service windows,
templates, checkpointed resource IDs, phone state, and QR codes survive. Pending template reviews remain
pending for manual review or resubmission. No network work resumes automatically.

Version-1 checkpoints migrate before live state changes. A valid migration creates
an owner-only `state.json.v1.<sha256>.bak` copy before use. Loading preserves the
original manifest and historical signed capture bytes; the next successful save
writes version 2. Keep this backup and the media directory with the older binary
when rolling back: older binaries cannot read version-2 manifests. Conflicting or
missing owners fail validation without partially restoring state.

Contact-book entries persist privately in the optional checkpoint `contact_book`
field, grouped by business portfolio. Older checkpoints without that field start
with an empty book; history is not used to repopulate it. Restore checks portfolio
ownership, phone/BSUID pairs and the 2,048-entry per-portfolio bound before changing
live state. Public snapshots and live events do not expose this private field.

Per-phone in-country storage configuration and business username/change-history
records persist in optional private checkpoint fields. They are absent from public
snapshots/SSE. Older checkpoints start without those settings; username restoration
checks phone ownership, global uniqueness, and bounded nonfuture change timestamps.

## Token introspection

`GET /{version}/debug_token?input_token=...` implements the
[Meta token debugger envelope](https://developers.facebook.com/docs/graph-api/reference/debug_token/).
Authenticate as Meta's onboarding guide does, with a System User token: any token
Graph accepts (the admin token, an active issued token, or in lenient mode any
token). An app token, Bearer `{app_id}|{PALOMAR_APP_SECRET}`, also works (or
`access_token` with normal header precedence). The seeded app ID is
`1000000000000001`; the default secret is `emulator-app-secret`. A token containing
`|` is always checked as an app token, even in lenient mode. Wrong tokens, app IDs or
secrets return HTTP 401/code 190 without echoing credentials.

Introspection recognizes the configured admin token and active issued tokens.
Arbitrary lenient-mode tokens return `data.is_valid=false`, as do revoked/expired
issued tokens. Valid responses contain `app_id`, `application`, `type=SYSTEM_USER`,
`is_valid`, `expires_at`, `data_access_expires_at`, `scopes`, and `granular_scopes`.
Expiry `0` means no expiry. Read-only tokens expose the management scope; read/write
and admin tokens also expose the messaging scope. Each `granular_scopes` entry for an
issued token carries `target_ids: [waba_id]`, so onboarding code can read the shared
WABA ID from `granular_scopes[0].target_ids[0]`. The admin token covers every WABA
and, like Meta's system-user sample, lists scopes without `target_ids`. Issued tokens
also report `issued_at` (creation time); the admin token has no issue time and omits
it. No synthetic `user_id` is claimed. Only GET is supported.

Credential creation accepts optional `expires_at` (future Unix seconds, as a number
or a base-10 string, so form fields work).
An issued token expires at that exact second for Graph access and introspection.
Omit it for the existing nonexpiring behavior. Metadata lists include `issued_at` and `expires_at`
(null when unset); expiry does not remove the retained credential record, so revoke
expired credentials to reclaim capacity. Issued tokens remain ephemeral across
reset, restart, checkpoint restore, and deletion of their owning WABA.

### Retained message status journal

New messages include `status_journal` in local conversation records and live
message updates. It is part of the existing JSON checkpoint. Each journal has
`complete` and an `entries` array containing the observed `status`, Unix-second
`timestamp`, `origin` (`transition` or `recovery`), and an optional `error_code`.
The message itself supplies the owning WABA, phone, user and accepted template
snapshot, so later template edits cannot reassign its history.

`complete: true` means observation began at local message creation. Older
checkpoints can omit the field entirely. Their earlier history remains unknown;
when a new transition occurs, Palomar starts a `complete: false` journal with only
that observation. Original message timestamps, including simulated backdated
inbound timestamps, remain separate from journal observation times. Entries stay
in recording order even if the supplied wall clock moves backward.

The lifecycle bounds each journal to five entries, with at most 1024 retained
messages (5120 entries). Evicting a message evicts its journal; reset clears both.
Repeated reads/plays do not add entries. Restore rejects invalid sequences,
oversized journals or histories that disagree with their owning message before
changing live state. Interrupted outbound delivery appends one local recovery
failure (`131000`) at restore time and emits no fabricated webhook. Restoring that
already failed message again does not append another failure.

These observations provide local history for future reporting. They do not expose
Meta's Graph message-history/analytics endpoints or choose their status mapping,
bucket attribution or webhook-delivery reporting rules. Persistence keeps the
existing checkpoint save cadence and crash-loss window.
