# Local calling media investigation

Palomar currently emulates call signaling and status, not a working audio bridge.
The browser diagnostic below establishes a smaller prerequisite: two disposable
local WebRTC peers can negotiate Opus and decode a known synthetic tone. It does
not route media through Palomar or validate Meta calling interoperability.

```sh
npm ci --prefix ui
PALOMAR_AUDIO_PROOF=1 npm run test:browser --prefix ui -- synthetic-audio.spec.ts --workers=1
```

Use the repository's pinned Node version and an installed Playwright Chromium.
This diagnostic does not need a built UI. It is opt-in because host ICE and audio
processing depend on browser execution support in the environment.

The source generates 440 Hz audio at 48 kHz without microphone access. ICE uses
host candidates only, with no STUN/TURN service. The receiving analyser must see
RTP bytes, decoded samples, nonzero RMS and the expected spectral peak. A silent
negative case demonstrates why receiving packets is insufficient. The receiver
output uses a silent audio sink and a zero-volume playback consumer; no human
audio is captured or played. The test closes both peers, tracks and audio contexts,
rejects an unavailable codec explicitly and verifies cancellation cleanup. Browser
DTLS/SRTP behavior is unchanged. The report attaches decoded audio measurements.

## Product bridge requirements

A future user-initiated bridge needs to forward the browser offer through the
native call webhook and apply the business answer from the Graph action. A
business-initiated bridge needs to deliver the business offer to the selected
simulated user and return that browser's answer through the documented signaling
path. The existing fixed SDP cannot provide a functioning transport.

Before exposing audio, establish exact native signaling fixtures, supported codec
and SDP contracts, and a peer lifetime tied to the call, account and simulator
session. Reset, termination, account removal and stale asynchronous completions
must close the correct peer. Bound active calls, negotiation time and retained
media. Test both directions, rejection, timeout, reconnect and cleanup with real
local browser peers. Never present a signaling status as proof that audio flowed.

SIP interoperability, remote NAT traversal, recording and transcription require
separate designs and validation. This investigation does not enable those features.

See Meta’s [calling integration patterns](https://developers.facebook.com/documentation/business-messaging/whatsapp/calling/integration-patterns) for the separation between Graph/webhook signaling and real-time media infrastructure.
