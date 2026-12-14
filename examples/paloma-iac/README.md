# WhatsApp setup as code, with Paloma

[Paloma](https://github.com/alphnology/paloma) describes a number's configuration in
YAML manifests and applies them idempotently. This example applies one manifest to
Palomar, so you can try the workflow, or test your own manifests, with no Meta account.

[`setup.yaml`](setup.yaml) holds four documents: the business profile, calling
settings, conversational automation (welcome message, ice breakers and commands) and a
message template.

## Run it

Start Palomar, then point Paloma at it through the environment:

```sh
palomar &

export PALOMA_GRAPH_URL=http://127.0.0.1:4590
export PALOMA_TOKEN=EMULATOR_TOKEN
export PALOMA_PHONE_NUMBER_ID=1000000000000201
export PALOMA_WABA_ID=1000000000000101
export PALOMA_API_VERSION=v26.0

paloma diff -f examples/paloma-iac/setup.yaml    # lists the drift, exits 1
paloma apply -f examples/paloma-iac/setup.yaml   # writes only what differs
paloma diff -f examples/paloma-iac/setup.yaml    # "in sync" for every document, exits 0
```

Applying again prints `unchanged` for every document and sends no write. The result is
visible in the portal, or with `paloma export profile`.

[`run.sh`](run.sh) runs the same sequence and fails if any step does not behave as
above. It expects a fresh instance, and can start one itself:

```sh
PALOMAR_BIN=target/debug/palomar PALOMA_BIN=/path/to/paloma sh examples/paloma-iac/run.sh
```

Palomar's CI runs this script against a pinned Paloma release on every change.

## Which manifest kinds work

| Kind | Against Palomar |
|---|---|
| `Profile`, `Calling`, `ConversationalAutomation`, `Template` | Export, diff and apply. `Calling` without a `sip` block, which Palomar rejects. |
| `QrCode` | Export, diff and apply for a code created first with `paloma qr create`. |
| `Account` | Export only; Palomar does not implement the WABA update. |
| `PhoneSettings` | Export only; Palomar emulates the calling settings and no others. |
| `Number`, `Commerce` | Not supported; Palomar lacks a field or edge they read. |
| `Webhook` | Paloma accepts only `https` callback URLs, so it cannot point at a local receiver. Use `paloma webhook` commands or Palomar's control API instead. |
