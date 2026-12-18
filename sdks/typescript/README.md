# Palomar TypeScript test controls

A source-available, unpublished Node client for dedicated local test instances.
Build with the repository's pinned Node version:

```sh
npm ci --prefix sdks/typescript
npm test --prefix sdks/typescript
```

Tests require `cargo build --locked` first. Override `PALOMAR_TEST_BINARY` with an
absolute path when needed. The package builds JavaScript and declarations under
`dist/`; it has no runtime dependencies and is not published by these commands.

```ts
import { Server } from "./dist/index.js";

const server = await Server.start("/absolute/path/to/palomar");
try {
  await server.client.inbound("15551230001", {
    text: { body: "A customer message" },
  });
  const inbound = await server.client.waitForMessage(
    (message) => message.direction === "inbound",
  );
  console.log(inbound.id);
} finally {
  await server.stop();
}
```

The server uses a strict, isolated process on an OS-assigned loopback port. It
does not inherit Palomar settings, persistence or real credential configuration.
`Server.start(binary, { token, appSecret })` accepts explicit test credentials for
the bot under test and callback HMAC verification; defaults are freshly generated.
Startup waits for health; shutdown is bounded and idempotent, including startup
failure. `Client` explicitly attaches to a supplied literal loopback HTTP origin
without resetting or owning that process. HTTP uses no proxies or redirects.

`inbound`, `read`, `play`, `flowAction`, `messages`, `captures`, `diagnostics` and
explicit `reset` wrap existing controls. `request` permits explicit local control
and versioned Graph paths. JSON bodies/responses and request/wait durations are
bounded; errors omit raw responses and credentials. Binary media upload is outside
this first client surface.

Message/webhook expectations consume each matching retained ID once per client;
their bookkeeping is pruned to the server's current window. Status expectations
poll exact current state. They can miss an intermediate status, reset or evicted
history and do not reconstruct historical transitions. There is no SSE cursor or
virtual-time API. Use predicates scoped to the intended phone/user/direction,
especially when tests share an explicitly attached instance. Cancellation is
available through `AbortSignal`.

Owned processes support manual business time; see [testing controls](../../docs/testing.md#manual-business-time). Advance or drain explicitly through `request`; polling does not advance time.
