# Synthetic reproduction bundles

Export an isolated test fixture, including its retained media, without copying a
checkpoint directory. The local controls are:

```sh
curl -fsS -X POST http://127.0.0.1:4590/_palomar/bundles/export \
  -H 'Content-Type: application/json' \
  -d '{"policy":"synthetic-only"}' -o palomar-reproduction.json

curl -fsS -X POST http://127.0.0.1:4590/_palomar/bundles/import \
  -H 'Content-Type: application/json' --data-binary @palomar-reproduction.json
```

Export requires the explicit `synthetic-only` declaration. Message contents,
contact cards, Flow JSON and media are copied verbatim: the declaration does not
detect or redact personal information inside fixture content. Use synthetic data.

The format is a version-1 JSON container around a version-2 checkpoint manifest,
with a SHA-256 manifest checksum and base64 media blobs checked against their hashes
and sizes. It has no filesystem paths or compression. The encoded bundle is limited
to 64 MiB and 128 distinct media blobs; the target's media capacity also applies.
Checksums establish consistency, not an author's identity. Ordinary checkpoint JSON
is not a reproduction bundle, and the on-disk checkpoint format is unchanged.

## Sharing and restore behavior

Export removes private PINs, callback configuration, captured webhook history,
resumable upload handles, transient calls, Flow preview credentials and external
Flow endpoints. Configure callbacks and Flow endpoints on the target explicitly;
request fresh Flow preview and media download URLs there. Two-step PINs must be
configured again. Startup configuration, admin tokens and signing secrets come
from the target and are never imported from the source.

Import validates the complete manifest, owner references and every media blob before
replacing state. Duplicate, missing or extra blobs, invalid hash/path strings,
unsupported fields/versions and inconsistent owners are rejected without changing
live resources or media. Issued scoped credentials and outstanding upload handles
are revoked on a successful import.

Import does not resume message workers or send callbacks. Pending outbound messages
become failed with the existing checkpoint recovery error `131000`; their status
journals record recovery. Other retained message history remains available. The
local event stream receives a state reset. Normal business time is required;
manual-time mode remains incompatible with checkpoint-based persistence.

Rust callers can use `AppState::export_reproduction_bundle(SharingPolicy::SyntheticOnly)`
and `AppState::import_reproduction_bundle(&bytes)`. These synchronous methods perform
serialization and hashing; HTTP controls run that work on the blocking pool.
