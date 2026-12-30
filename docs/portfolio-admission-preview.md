# Local portfolio allowance preview

`POST /_palomar/portfolio-usage/preview` evaluates an explicit hypothetical allowance
against a copy of actual retained delivery observations. It never configures or
enforces a native quota, changes Graph fields, or alters the delivery ledger.

```sh
curl -s http://localhost:4590/_palomar/portfolio-usage/preview \
  -H 'Content-Type: application/json' \
  -d '{"phone_number_id":"1000000000000201","recipient":"15551230001","allowance":250}'
```

The phone determines the portfolio. `recipient` accepts a valid canonical number
(optional `+`) or an existing BSUID resolvable in that portfolio. Parent IDs and
foreign BSUIDs fail. `allowance` must be 250, 2000, 10000, 100000 or `"unlimited"`;
these are explicit local fixtures, not native tier enum names. Unknown parameters
and nonexistent phones fail. No client-supplied owner ID is accepted.

The response identifies `scope: local_portfolio_allowance_preview`, `enforced: false`,
owner/phone, observation time, the numeric allowance (null when unlimited), `unlimited`,
`local_admission`, `observed_unique_recipients`, `complete_local_window`,
`outside_service_window` and `window_seconds` (86400).

`local_admission` is one of:

- `exempt`: the selected phone/recipient has a current local service window.
- `existing_recipient`: the recipient already has a retained qualifying delivery.
- `available`: retained usage is below the explicit allowance, or it is unlimited.
- `exhausted`: retained usage meets the hypothetical allowance for a new recipient.

Usage deduplicates actual delivered recipients outside service windows across all
phones/WABAs of the portfolio. Acceptance, failures and callbacks do not add usage.
The exact rolling 24-hour boundary is excluded. Preview does not reserve capacity;
multiple previews do not consume slots. Actual delivery observations remain truthful
regardless of a hypothetical exhausted result.

Counts can be lower bounds. `complete_local_window` follows existing observation
gaps and remains false until a full uninterrupted window is observed; restore starts
a new gap. No earlier history is reconstructed. `available` does not promise native
admission. Clock regression behind recorded delivery time is rejected instead of returning a misleading zero.
No new state is persisted. Local controls use existing listener protections outside
Graph authentication. Native tier eligibility and exhaustion errors remain unsupported.
