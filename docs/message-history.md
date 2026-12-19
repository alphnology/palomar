# Message history compatibility

Palomar does not implement the native Graph message-history lookup or its events
edge. Local status journals are implemented, but they are bounded observations,
not a Meta message-history resource.

## Current local behavior

`GET /_palomar/state` and snapshots expose the retained message's optional
`status_journal`. New messages record actual local transitions, including their
observation time, failure code when present and recovery origin. Older checkpoints
may lack a journal; later observations are partial. Message eviction removes its
journal. Callback captures and attempts have independent retention limits.

`GET /_palomar/traffic` summarizes these observations with explicit coverage limits;
see [local traffic summaries](testing.md#local-traffic-summaries). These local admin
APIs do not supply native history IDs, native history pagination, or a complete
historical archive.

## Primary contract evidence

Reviewed on December 19, 2026 for Palomar's v26.0 compatibility target.

| Source | Established details | Remaining limit |
| --- | --- | --- |
| [Meta events reference](https://developers.facebook.com/documentation/business-messaging/whatsapp/reference/message-history/whatsapp-business-message-history-events-api) | Events use `delivery_status`, a cursor/node envelope, default fields, and limits of 1–100 with default 25. Statuses are `ACCEPTED`, `DELIVERED`, `ERROR`, `READ`, `SENT`; callback outcomes are `SUCCESS` or `ERROR`. | Does not settle how to obtain a v26.0 history record or map every local transition. |
| [Official OpenAPI](https://github.com/meta/openapi/blob/e96a1c9dbf240c2937b6a95920685230458e346b/business-messaging-api_v23.0.yaml) | Describes `/{phone}/message_history` and an optional message-ID filter. | The file targets v23.0; its events filter and enums conflict with the current reference. |

The current reference index lists the events page. That inventory is insufficient
to establish whether an unindexed lookup is available in a particular API version.
An SDK's omission of an operation likewise does not prove that Graph lacks it.

## Evidence needed before implementation

Capture these cases using controlled assets and the explicit v26.0 version. Record
HTTP status, exact response structure, requested fields and paging links, with
credentials removed and any other redactions identified.

| Case | Question to resolve |
| --- | --- |
| Known outbound message, default and explicit fields | Lookup envelope, history ID and ownership relationship |
| Well-formed unknown message ID | Empty results versus an error |
| History events, default and expanded fields | Field selection and optional values |
| Sent, delivered, read, failure and voice playback | Actual status mapping and timestamp meanings |
| Callback success, retry, exhaustion and no callback | Callback attribution and omitted/pending outcomes |
| Multiple pages, both directions | Ordering and cursor behavior |
| Two controlled business numbers | History isolation without leaking another owner's messages |

Local recovery failures must not be presented as observed Meta events. Retained
webhook bodies cannot establish a durable association after capture eviction, and
replaying a callback cannot imply that a native status happened again. The native
adapters remain unimplemented until these questions are resolved. This research
record does not claim a live Graph conformance run.
