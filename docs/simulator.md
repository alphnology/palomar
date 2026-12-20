# Portal and simulator

The developer portal (`/portal`) shows accounts, numbers, messages, webhooks and
settings. The simulator (`/simulator`) shows each simulated user's WhatsApp. Both
are embedded in builds made with `--features embed-ui` and update live.

## Light and dark themes

The portal, the simulator and the one-user chat page come in light and dark themes.
The switch in the top bar picks **Light**, **Dark**, or **System**, which follows the
operating system's setting and is the default. The choice is saved in that browser's
local storage, applies to every Palomar page there, and never reaches the server. The
simulated phones switch to WhatsApp's own dark colors.

## One user's chat

Each simulated user has a link of its own that opens just their WhatsApp, without the
portal or the simulator's controls:

```text
/simulator/users/15551230001
/simulator/users/15551230001?waba=1000000000000101&phone=1000000000000201&view=mobile
```

- `waba` picks the account whose business numbers appear in the chat list. Without it the
  chat opens the QR's owning account when `qr` is set, otherwise the account the user
  talked to last, or the default account. A missing explicit account shows an unavailable
  state instead of opening another account.
- `phone` opens that number's chat; choosing a chat updates the link.
- `view=web` shows a WhatsApp Web style browser view, with the chat list beside the
  conversation. `view=mobile` shows the full-screen phone. Without it the view follows the
  window width, and the Browser/Mobile switch changes it.
- `qr=CODE` works as in the simulator, prefilling the QR link's message only in its
  owning number's chat. Switching views or chats preserves the QR parameter.

The bar above the chat switches account and view and takes the user online or offline.
In the simulator, **Open in its own window** and **Copy link** on each phone give the
link. The page uses the same live connection as the portal, so it shows only this user,
but it does not hide other users' data.

## Recording customer audio

In the simulator, expand **Record audio** and explicitly start microphone capture.
Preview, discard or send the clip to the selected business. Permission is requested
only when recording starts. Capture stops after 60 seconds or 5 MiB.

The browser must encode supported Ogg/Opus or MP4 audio. Genuine Ogg/Opus is sent as
a voice note; MP4 is ordinary audio. WebM is never relabeled. Unsupported browsers
can still attach a supported audio file. Microphone access requires a secure browser
context such as localhost.

Resetting history or changing the conversation cancels pending capture and uploads.
A failed upload preserves the preview for an explicit retry. Closing the recorder
releases microphone tracks and temporary preview URLs.

## Load a large instance

`scripts/seed-scale.mjs` fills a running server so the portal and simulator can be tried
at scale. By default it creates 500 businesses, 500 WABAs (spread over the businesses),
500 registered business numbers (spread over the WABAs), and 500 simulated users:

```sh
node scripts/seed-scale.mjs                      # 500 of each
node scripts/seed-scale.mjs --messages 400       # plus 400 user/business exchanges
node scripts/seed-scale.mjs --reset --wabas 50 --phones 100 --users 200
node scripts/seed-scale.mjs --help
```

It talks to `$PALOMAR_URL` or `http://127.0.0.1:4590` (`--url` overrides) and uses
`EMULATOR_TOKEN` for Graph calls (`--token`). Names and numbers are deterministic, so a
rerun only adds what is missing; `--messages` always adds new exchanges. The instance
holds up to 1024 businesses, WABAs, business numbers, and simulated users, and keeps the
newest 1024 messages. Start the server with `--persist <file>` to keep the result.

The portal and simulator stay usable at that size. Account, business-number, and user
fields become type-to-filter pickers above 12 entries, and the account, business,
simulated-user, and chat lists show 50 entries at a time with a filter. The simulator
shows users side by side only while 8 or fewer are listed; search narrows the list.
An account with more than 5 business numbers lists them in a searchable table on
**Phone numbers**, where **Manage** opens one number's settings; the overview shows the
first 3 phone number IDs and links to the full list.

## Terminal customer simulator

The [Python test-control SDK](../sdks/python/README.md#terminal-customer-simulator)
includes `palomar-simulator`, a dependency-free line interface for an existing local
instance. Select a business number and simulated user, send text, reply and mark
messages read. It never starts, stops or resets the server. Use `--once` for a
read-only snapshot or `/watch` to poll the latest retained conversation. This is
developer tooling rather than a native Graph API.
