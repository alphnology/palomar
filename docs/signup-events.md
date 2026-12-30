# Embedded Signup event fixtures

Generate session event fixtures locally with
`POST /_palomar/signup-events/preview`. This administrative control returns a
`payload` object and its JSON `body`, suitable for testing a session-event parser.
It creates no accounts, grants, tokens or callbacks and does not contact Meta.

```sh
curl -fsS http://127.0.0.1:4590/_palomar/signup-events/preview \
  -H 'Content-Type: application/json' \
  -d '{"action":"close_final","version":"v5","phone_number_id":"1000000000000201","account_kind":"cloud"}'
```

Supported local actions:

| Action | Inputs |
| --- | --- |
| `finish`, `close_final` | Optional string `version`, existing `phone_number_id`, `account_kind` (`cloud` or `business_app`) |
| `cancel` | A documented `current_step`; `PERMISSIONS` is excluded because Meta does not emit it |
| `error_report` | Synthetic `error_message`, positive integer `error_code`, opaque `session_id`, string `timestamp` in milliseconds |

Finish assets come from the number's actual WABA and business portfolio. The account
kind selects a synthetic event variant; it does not change that number's lifecycle.
Fixtures cover WhatsApp-only v4/v5 payloads. Retired versions (including their
previews), missing versions and invalid version strings fall back to v4.
Other products' assets and multi-WABA signup are outside this fixture subset.

Closing the final screen produces finish session info. The local diagnostic
`meta_authorization_code_expected` is true only for the Finish button; it records
whether Meta would also return a code to its separate response callback. The
diagnostic is outside the native payload. This preview never issues an actual code.
Reported-error fixtures preserve the supplied text/code; they do not predict Meta
eligibility failures or imply that the user abandoned the flow.

All values are bounded local fixtures. Unknown parameters,
unemitted cancel steps and malformed types fail through the existing local-control
error handling. The endpoint inherits browser origin isolation. Local administrative
controls use the instance's trusted tooling boundary rather than Graph token scopes.

## Remaining signup integration

The hosted browser/SDK bridge and native OAuth exchange remain unavailable. Reviewed
current primary guides do not establish exact invalid/reused/expired/wrong-app code
exchange failure envelopes. Local control errors must not become guessed OAuth
errors. See the [integration plan](plans/embedded-signup.md).

Sources: [Implementation](https://developers.facebook.com/documentation/business-messaging/whatsapp/embedded-signup/implementation),
[abandoned screens](https://developers.facebook.com/documentation/business-messaging/whatsapp/embedded-signup/errors),
[version 5](https://developers.facebook.com/documentation/business-messaging/whatsapp/embedded-signup/version-5).

See [Local signup code fixtures](signup-codes.md) for related local controls.
