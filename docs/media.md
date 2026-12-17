# Media

Uploading, storing and sending media, by uploaded ID or by link, plus resumable
uploads for template headers.

## Media library

The portal supports file upload, download, and deletion. API equivalents:

```sh
curl -H 'Authorization: Bearer EMULATOR_TOKEN' \
  -F messaging_product=whatsapp -F 'file=@examples/sample.txt;type=text/plain' \
  http://127.0.0.1:4590/v26.0/1000000000000201/media
# Use the returned id:
curl -H 'Authorization: Bearer EMULATOR_TOKEN' \
  http://127.0.0.1:4590/v26.0/MEDIA_ID
# Fetch the returned url with the same Authorization header for the original bytes.
curl -X DELETE -H 'Authorization: Bearer EMULATOR_TOKEN' \
  http://127.0.0.1:4590/v26.0/MEDIA_ID
```

Upload requires `messaging_product=whatsapp` and exactly one `file` with a filename.
Specify its Content-Type or a `type` field; concrete declarations must agree.
Media IDs are numeric strings, as Meta's are; checkpoints from older versions keep their
`media.palomar.*` IDs. `use_case=call_voicemail_announcement` marks a
[voicemail announcement](#voicemail-announcements); an optional `description` is
accepted and not kept, since Meta never returns it.
Following [Meta’s media guide](https://developers.facebook.com/documentation/business-messaging/whatsapp/business-phone-numbers/media),
media IDs from Graph uploads expire after 30 days. The simulator's media upload
route, which stands in for media received from a WhatsApp user, uses seven days
from upload. Expired IDs cannot be read, downloaded (even with a still-valid signed
URL), or sent again. Palomar uses its existing unavailable-media errors because
Meta does not document a distinct expired-ID error. Uploads and sends reclaim
expired storage; historical messages keep their frozen metadata. Deadlines survive
checkpoints. Older checkpoints without a deadline use 30 days from `created_at`.
Voicemail announcements are exempt, as described below.

Metadata returns `id`, `messaging_product`, `url`, `mime_type`, hexadecimal `sha256`,
and numeric `file_size`. GET supports `fields`; GET/DELETE optionally check
`phone_number_id` ownership. Download URLs expire after five minutes and still
require token authentication. Retrieve metadata again to refresh an expired URL.
Downloads preserve bytes and use attachment/no-store/nosniff headers.
Inbound media webhooks carry the same signed, expiring download URL as `url` in the media
object, next to `id`, `mime_type` and `sha256`, as in Meta's
[media webhook references](https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/reference/messages/image).
The URL is signed when the webhook is captured, so a webhook held for an offline
callback, retried, or redelivered from the console may carry an expired `url`; fetch
`GET /{media-id}` for a fresh one.

| Formats | File limit |
|---|---|
| JPEG, PNG | 5 MiB |
| WebP static / animated | 100 / 500 KiB |
| AAC, AMR, MP3, MP4 audio, Ogg Opus; MP4 and 3GPP video | 16 MiB |
| UTF-8 plain text, PDF, Word, Excel, PowerPoint (legacy and OpenXML) | 100 MiB |

These limits follow the [supported media families](https://docs.aws.amazon.com/social-messaging/latest/userguide/supported-media-types.html).
Palomar checks basic signatures, UTF-8 text, and an Ogg Opus marker. It does not
fully decode containers, validate codecs, or enforce sticker dimensions. Signature
fixtures deliberately exercise this subset; acceptance does not prove Meta acceptance.
Outbound messages accept an uploaded ID ([Sending uploaded media](#sending-uploaded-media))
or a `link` that Palomar downloads before sending ([Sending media by link](#sending-media-by-link)).
Simulated users send inbound media from files stored with `POST /_palomar/media`
(see [messaging](messaging.md#structured-messages-and-inbound-attachments)). Range requests on downloads are not implemented.
Opt-in checkpoints retain media files across restarts (see Persistence).

Storage is in memory: at most 128 files and 128 MiB total by default. Configure
`--media-store-bytes` between 1 byte and 512 MiB. Full storage returns HTTP 429;
delete files or reset state to recover. At most two uploads are processed at once,
with a 100 MiB plus 64 KiB multipart envelope and the usual 30-second request deadline.
Reset cancels pending uploads and clears files; IDs are not reused within a process.
Snapshots, `GET /_palomar/media`, and live events contain metadata only.

The isolated multipart decoder accepts browser FormData, curl and Ruby multipart-post
(Faraday) one-file uploads: CRLF framing, up to eight parts, 8 KiB headers and scalar
fields. A part may declare the identity transfer encodings `binary`, `8bit` or `7bit`;
other transfer encodings, duplicate fields, preamble, epilogue and nested multipart are
rejected. It is not a general
multipart implementation; replacing it with `multer` remains a follow-up when that
dependency is available. Malformed bodies return Graph error envelopes.

Absolute download URLs use the configured listener origin, never the request Host
header. For reverse proxies, set `PALOMAR_PUBLIC_URL=https://emulator.example`
(an HTTP(S) origin without credentials, paths, queries, or fragments). Wildcard
listeners use loopback in generated URLs unless overridden. The portal downloads
through its same-origin API/proxy path and keeps tokens out of URLs.

## Sending uploaded media

The portal's **Media library → Send uploaded media** form selects an uploaded file,
its owning business number, and a recipient. Captions are available for image,
video, and document messages; only documents accept a filename override.
API clients use Paloma's media envelope and Meta's [uploaded media ID shape](https://whatsapp.github.io/WhatsApp-Nodejs-SDK/api-reference/messages/document/):

```sh
curl -H 'Authorization: Bearer EMULATOR_TOKEN' -H 'Content-Type: application/json' \
  http://127.0.0.1:4590/v26.0/1000000000000201/messages \
  -d '{"messaging_product":"whatsapp","to":"15551230001","type":"document","document":{"id":"MEDIA_ID","caption":"Your document","filename":"report.txt"}}'
```

Audio objects accept Meta's optional boolean
[`voice`](https://developers.facebook.com/documentation/business-messaging/whatsapp/messages/audio-messages):
`true` sends a voice message (Meta requires an Ogg/Opus file), `false` or omitted sends
basic audio. Other media types reject `voice`.

Use `type=image|document|audio|video|sticker` with a matching object. The uploaded ID
must exist and belong to the sending phone. JPEG/PNG map to image, WebP to sticker,
audio/video MIME families to their corresponding types, and the supported text/PDF/
Office formats to document. MIME/type mismatches fail before accepting a message.
Captions fit 1,024 characters (empty captions are allowed), with newline/tab allowed.
Audio/sticker captions are rejected. Document filenames fit 1–255 bytes without
path separators or control characters; otherwise the upload filename is retained.
A send names exactly one of `id` or `link` (see below); unknown media fields are rejected. JSON
and URL-encoded media objects are supported. Invalid references/options return
Graph `131009` before message/session creation or fault consumption.

Media sends share auth, registration, blocking, reply context, callback data,
capacity limits, offline delivery, read receipts, and signed `messages` status
webhooks with text. They use the free-form service window when enforcement is on;
sending media does not open that window. Fault rules match the exact media kind.

Acceptance atomically snapshots attachment ID, kind, filename, MIME, SHA-256, size,
and caption. Snapshots/live events contain metadata only; file bytes remain solely
in the budgeted media store. **Deleting an uploaded file frees its storage and makes
attachments unavailable for preview/download, including in pending messages.**
Already accepted messages still complete their lifecycle and retain metadata/captions;
new sends using the deleted ID fail. Reset clears both messages and files.

Simulator attachment cards escape captions and filenames. Use **Attachment access
token** for strict-mode credentials; it defaults to `EMULATOR_TOKEN` and stays in
memory. Previews load only after a click, using authenticated metadata retrieval and
a fresh signed URL through the local API/proxy. Tokens never enter URLs. One global
attachment preview is active at a time; closing/switching it, changing credentials,
filtering it out, or deleting the file aborts pending reads and revokes its object URL.
Images/stickers use image elements; audio/video use native controls; documents offer
an explicit download rather than inline HTML/PDF rendering. Unsupported codecs show
browser errors and remain downloadable. Image/video codec validation still has the
upload limitations above, and downloads may load the full file (up to 100 MiB).

## Voicemail announcements

Meta's [call settings guide](https://developers.facebook.com/documentation/business-messaging/whatsapp/calling/call-settings#voicemail)
uploads the audio a caller hears before leaving a voicemail through this same endpoint:

```sh
curl -H 'Authorization: Bearer EMULATOR_TOKEN' \
  -F messaging_product=whatsapp -F use_case=call_voicemail_announcement \
  -F 'description=Default announcement (English)' \
  -F 'file=@greeting.ogg;type=audio/ogg' \
  http://127.0.0.1:4590/v26.0/PHONE_NUMBER_ID/media
```

The file must be `audio/ogg` with Opus; Meta's limit of under 60 seconds is not checked,
because Palomar does not decode audio. Such media "can only be used as a voicemail
announcement and cannot be sent as a regular message", so a message that names it is
refused with code 131009. Then name it in the number's settings:

```json
{"calling": {"voicemail": {"status": "ENABLED", "triggers": ["REJECT", "TIMEOUT"],
  "audio": {"default": {"announcement_media_id": MEDIA_ID, "timeout_seconds": 20}}}}}
```

Meta requires the announcement to come from such an upload but documents no error for
any other ID. Palomar checks it when the settings are saved: an ID that is not an
announcement this number uploaded is refused with code 100. `announcement_media_id` is
an integer in Meta's guide; the string the upload returns is accepted too. A voicemail
update replaces the stored one (Meta documents that for `call_hours` and is silent on
voicemail). `ENABLED` needs at least one trigger and an announcement, and
`timeout_seconds` is 0 to 30. A `TIMEOUT` trigger without `timeout_seconds` is stored as
sent, since Meta says the trigger is then disabled. Meta exempts announcements from the
30-day media lifetime; Palomar preserves that exemption.

## Sending media by link

Business sends of `image`, `document`, `audio`, `video` and `sticker` messages, template
media headers, and reply-button and CTA URL media headers accept a hosted `link`
instead of an uploaded
`id`, following Meta's [image message](https://developers.facebook.com/documentation/business-messaging/whatsapp/messages/image-messages)
and sibling pages. The **Media library → Send media from a link** form sends one from the
portal.

```sh
curl -H 'Authorization: Bearer EMULATOR_TOKEN' -H 'Content-Type: application/json' \
  http://127.0.0.1:4590/v26.0/1000000000000201/messages \
  -d '{"messaging_product":"whatsapp","to":"15551230001","type":"image","image":{"link":"https://example.com/aloe.png","caption":"Aloe"}}'
```

Links must be `http` or `https`, without credentials, and at most 2,048 characters
(an emulator bound); a malformed link, or both `id` and `link`, fails with `131009`
before the message is accepted. Like Meta, Palomar accepts the send and downloads the
file before sending it, during the configured sent delay. The download is bounded
(20 seconds, 5 redirects, 100 MB, four at a time) and checked with the upload rules:
the response's `Content-Type` (or the link's extension when it is missing or
`application/octet-stream`) must suit the message type, and the bytes must match that
format and its size limit. If the download fails or the file doesn't fit, the message
fails with a `messages` status webhook carrying `131053` ("Media upload error"), with
the reason in `error_data.details`, for example `The media link returned HTTP 404.`.
On success a media message records the file's MIME type, SHA-256 and size; the bytes
are not stored, and `id` stays empty. A document without a `filename` takes the last
segment of the link's path. The simulator previews linked media straight from its link
and shows the host it came from. Links to `localhost` work, so a local file server can
host test media.

## Resumable uploads

Meta's [Resumable Upload API](https://developers.facebook.com/docs/graph-api/guides/upload)
issues the file handles that media template headers use as examples and that set a
business profile picture (`profile_picture_handle`, see
[accounts](accounts.md)). Start a session on
the app, upload the bytes with a `file_offset` header, and use the returned handle:

```sh
curl -X POST -H 'Authorization: Bearer EMULATOR_TOKEN' \
  'http://127.0.0.1:4590/v26.0/1000000000000001/uploads?file_name=header.png&file_length=2048&file_type=image/png'
# {"id":"upload:session.0000000000000005"}
curl -X POST -H 'Authorization: OAuth EMULATOR_TOKEN' -H 'file_offset: 0' \
  --data-binary @header.png 'http://127.0.0.1:4590/v26.0/upload:session.0000000000000005'
# {"h":"4::handle.0000000000000006"}
```

`file_type` is `application/pdf`, `image/jpeg`, `image/jpg`, `image/png`, or `video/mp4`,
and `file_length` is 1 byte to 100 MiB. Steps 2 and 3 accept `OAuth` (Meta's examples)
or `Bearer` (as SDKs send) authorization; scoped WABA credentials cannot use these
app-level routes. `GET /upload:<id>` returns `{"id":…,"file_offset":n}` to resume from.
Meta documents only the completed `{"h":…}` response; a body that stops short keeps
the session open and returns the same offset object, and an offset other than the
bytes already received is rejected. Completed bytes must match `file_type` and its
media size limit; they are hashed and dropped, never stored or served. A failed
completion closes the session.

Resumable bodies share the two-upload concurrency limit with media uploads, and
hashing runs as tracked blocking work. Reset, checkpoint restore, and shutdown
cancel pending body reads; old requests cannot commit handles into the new state.
A body that sends nothing for 5 seconds (an emulator bound) is interrupted and fails,
releasing its upload slot; the bytes that arrived are kept, so `GET` reports the
offset to resume from.

At most 64 sessions stay open, and their declared lengths share the media storage
budget. Up to 128 handles are kept with file name, type, size and SHA-256, appear in
`/_palomar/state` under `uploads`, and survive checkpoints; open sessions and reset do
not. Meta documents no handle lifetime, so handles do not expire.

## Upload authentication, sessions and recovery

Media and Flow asset uploads authenticate Bearer/query credentials before reading
bodies or reserving normal upload slots. Body-only `access_token` must occur in a scalar multipart
preamble before the file, within 16 KiB and three seconds. File-before-token and
oversized/slow unauthenticated preambles return authentication errors. Prefer a
Bearer header for SDK compatibility. A supplied invalid query credential is rejected
early even if a later multipart field would otherwise override it; authenticated
header/query uploads retain normal file ordering and post-read revocation checks.

The portal keeps a default credential and explicit WABA overrides only in mounted
session memory. Navigation preserves them; reload clears them. Reset/restore clears
invalidated issued credentials without substituting an admin credential. Attachment
previews use the credential present when opened; reopen after editing it.

Repeated incompatible live events stop automatic downloads after three failures and
offer Retry. Recovery incidents can be dismissed. Only a focused simulated user's
new business messages are announced; reconnect/reset history is not announced.
Enter sends text, Shift+Enter inserts a newline, and IME composition never submits.

Checkpoint restore checks present reply/media/template owners and conversations;
deleted or evicted targets remain valid frozen history. Existing corrupt media fails
closed on save/restore. Preserve the manifest and its `.media` directory for diagnosis,
then restore a known-good pair or start with a new `--persist` path. Do not overwrite
individual blobs or discard the only backup to force a save.

Live wire fixtures and their regeneration command are documented in
[tests/fixtures/README.md](../tests/fixtures/README.md).
