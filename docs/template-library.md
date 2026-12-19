# Template Library compatibility

Palomar does not browse Meta's Template Library or create templates from its
catalogue. Ordinary template management and authentication templates remain
available through their existing component-based request paths.

## Explicit unsupported-input behavior

Ordinary template creation, node edits and their archive/unpause action handlers
reject a supplied `library_template_name`,
`library_template_button_inputs`, `library_template_body_inputs`, or
`library_template_body_param_inputs` with an explicit code 100 limitation error.
This includes empty or null values and applies to JSON and form requests. Rejection
happens before creating, editing, archiving or otherwise changing a template.

Previously, including ordinary components could cause these inputs to be ignored
while creating a `PENDING` ordinary template. The error now describes the emulator's
unsupported library mode. Native validation errors for the same inputs remain
unverified. Ordinary requests that omit library inputs keep their existing behavior.

Reading a template with `fields=library_template_name` still omits that unset field;
rejecting library writes does not add a stored library origin or change field reads.

## Primary evidence

Reviewed on December 19, 2026 for Palomar's v26.0 compatibility target.

The [Meta guide](https://developers.facebook.com/documentation/business-messaging/whatsapp/templates/template-library)
describes global catalogue browsing at `/message_template_library`, filters, and
creation through a WABA's `/message_templates`. Its browse example shows one entry
rather than a complete list envelope. The example request points at a different
edge. The introduction mentions authentication while the creation table requires
`UTILITY`; form-button terminology also differs between text and example. These
inconsistencies remain unresolved.

Meta's [official Python SDK 26.0.0](https://github.com/meta/facebook-python-business-sdk/blob/77aa28568809e8b6394b85006c45d13229a2637a/facebook_business/adobjects/whatsappbusinessaccount.py)
confirms library creation input names and client-side types:

| Input | SDK type |
| --- | --- |
| `library_template_name` | string |
| `library_template_button_inputs` | list of maps |
| `library_template_body_inputs` | map |
| `library_template_body_param_inputs` | list of maps |

The final field is absent from the mirrored request reference. SDK declarations
establish client input support, not server validation outcomes, catalogue contents,
a versioned browse response or successful rendering of those inputs.

## Evidence needed before native support

| Case | Required evidence |
| --- | --- |
| Unfiltered and filtered catalogue reads | Complete envelopes and how each filter affects results |
| Paging, if supplied by the response | Cursor parameters, ordering and actual next/previous links |
| A known library entry and its created template | Exact content, inputs, status and `library_template_name` readback |
| URL, phone, Flow and authentication entries | Supported button/category combinations and required inputs |
| Unknown entry, missing inputs, conflicting components | HTTP status and exact native error contracts |
| Body input variants | Meaning and validation of each field, including the SDK-only declaration |
| Send-time parameter checks | Confirmed constraints; the guide supplies no complete length ranges |

Use controlled test assets and explicit v26.0 requests. Preserve data types and
response structure; remove credentials and identify redactions. Creation and sending
are live mutations and require a separately authorized test setup. This investigation
performed no live Graph calls.

A catalogue fixture strategy must also be explicit before exposing native routes.
The two guide examples are not a complete catalogue; `delivery_update_1` must not be
invented merely to make a client test pass. Library list/create compatibility cases
remain unresolved. No provisional list envelope or fabricated library content is
introduced by the input-handling fix.
