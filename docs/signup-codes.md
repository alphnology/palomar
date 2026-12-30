# Local signup code fixtures

These local administrative controls exchange one-use codes for existing WABA-scoped
credentials. They do not implement Meta OAuth, browser login or app-secret validation.
Like other `/_palomar` controls, they are local tooling, outside Graph authentication;
protect the emulator listener with the existing host/origin/network configuration.

```sh
curl -s http://localhost:4590/_palomar/signup-codes \
  -H 'Content-Type: application/json' \
  -d '{"phone_number_id":"1000000000000201"}'
curl -s http://localhost:4590/_palomar/signup-codes/redeem \
  -H 'Content-Type: application/json' \
  -d '{"code":"<returned code>","app_id":"<returned app_id>"}'
```

Issuance derives existing business/WABA ownership from the phone. The response
identifies `scope: local_signup_fixture`, `code`, `app_id`, `assets`, `expires_at`
and `token_access: read_write`. A code expires exactly 300 seconds after issuance,
is bound to the emulator app and permits one successful redemption. It cannot
authenticate Graph calls, including in lenient mode. A wrong app or full credential
store does not consume it; an observed expired code cannot revive after clock rewind.
Unknown parameters and nonexistent assets fail explicitly.

Redemption returns `access_token` and credential metadata in `data`, matching the
[scoped credential controls](configuration.md). The token permits reads and writes
in the selected WABA, including its other phones; Graph access to foreign WABAs or
the business is denied. Local controls remain outside Graph authentication.
No assets, finish event, subscription or native login session are created.
Responses containing secrets set `Cache-Control: no-store`.

The limits are 64 unexpired code records (including consumed records) and 64
credentials. Issuance prunes expired codes. Only code hashes are stored. Codes and
credentials are ephemeral, excluded from checkpoints and cleared on reset/restore;
WABA deletion revokes that WABA's codes. Diagnostics omit request bodies, and lists
do not disclose codes or tokens. Never place secrets in request URLs.
