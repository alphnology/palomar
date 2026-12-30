# Marketing preference contract foundation

The domain crate models stop/resume transitions, local idempotent repeated actions,
integer-second timestamps and the sourced preference notification object. Phone,
child business-scoped user ID and parent ID omission is explicit fixture input.
Parent IDs are identification metadata and cannot be used as preference keys.
Interested/Not interested feedback is rejected as a different interaction.

The delivery rule returns error 131050 for a stopped recipient's marketing template.
Meta processes the send request and then reports failed delivery; this must not
become an HTTP rejection. Other message and template categories remain unaffected.
A future application adapter must check both before sending and before delivery.

## Application integration gate

The webhook console now offers signed, app-routed synthetic stop/resume samples
with owned phone metadata and checkpoint/redelivery support; see
[webhook samples](../webhooks.md#marketing-preference-samples). Samples do not
mutate delivery preferences. Live preference controls, persistence/reset, session
deletion and send-engine enforcement remain work.
The adapter must establish the exact preference scope across multiple numbers and
accounts in one portfolio before sharing a preference between those resources.
The source's phrase “from your business” alone does not establish that boundary.
No parent-level inheritance or global username/privacy enrollment is inferred.

The full envelope must use `field: user_preferences`, omit entry-level `time`,
and include metadata, contacts and the preference list. Override-capable callback
rules for messages/calls must not be applied to this field. Identifier bounds in
this model validate local fixture shapes; they do not establish native errors.

Sources:

- [Preference notification reference](https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/reference/user_preferences)
- [Marketing template delivery policy](https://developers.facebook.com/documentation/business-messaging/whatsapp/templates/marketing-templates)
- [Callback override allowlist](https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/override)
- [Error codes](https://developers.facebook.com/documentation/business-messaging/whatsapp/support/error-codes)

See [Marketing preference fixtures](../preference-fixtures.md) for related local controls.
