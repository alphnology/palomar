// Seed a running Palomar with many businesses, WABAs, numbers, and simulated users so the
// portal and simulator can be tried at scale. Reruns only add what is missing.
import { parseArgs } from "node:util";

const USAGE = `Usage: node scripts/seed-scale.mjs [options]

  --url <url>          Palomar address (default: $PALOMAR_URL or http://127.0.0.1:4590)
  --businesses <n>     Seed businesses to have (default: 500)
  --wabas <n>          Seed WABAs to have, spread over the businesses (default: 500)
  --phones <n>         Seed business numbers to have, spread over the WABAs (default: 500)
  --users <n>          Seed simulated users to have (default: 500)
  --messages <n>       Conversations to start: a user text and a business reply (default: 0).
                       Palomar keeps the newest 1024 messages, so up to 512 stay visible.
  --token <token>      Graph token for registering numbers and replies (default: EMULATOR_TOKEN)
  --concurrency <n>    Requests in flight (default: 8)
  --reset              Reset the instance to its original seed first
  --help               Show this help`;

const { values: options } = parseArgs({
  options: {
    url: { type: "string" },
    businesses: { type: "string", default: "500" },
    wabas: { type: "string", default: "500" },
    phones: { type: "string", default: "500" },
    users: { type: "string", default: "500" },
    messages: { type: "string", default: "0" },
    token: { type: "string", default: "EMULATOR_TOKEN" },
    concurrency: { type: "string", default: "8" },
    reset: { type: "boolean", default: false },
    help: { type: "boolean", default: false },
  },
});
if (options.help) {
  console.log(USAGE);
  process.exit(0);
}
function count(name, max = 9999) {
  const value = Number(options[name]);
  if (!Number.isInteger(value) || value < 0 || value > max) {
    console.error(
      `--${name} must be a whole number from 0 to ${max}.\n\n${USAGE}`,
    );
    process.exit(2);
  }
  return value;
}
const target = {
  businesses: count("businesses"),
  wabas: count("wabas"),
  phones: count("phones"),
  users: count("users"),
  messages: count("messages", 100000),
};
const concurrency = Math.max(1, count("concurrency", 64));
const base = new URL(
  options.url ?? process.env.PALOMAR_URL ?? "http://127.0.0.1:4590",
).origin;
const graph = { Authorization: `Bearer ${options.token}` };

const FIRST = [
  "Ana",
  "Ben",
  "Carla",
  "Diego",
  "Elena",
  "Farid",
  "Grace",
  "Hugo",
  "Iris",
  "Jon",
  "Kemi",
  "Luis",
  "Mara",
  "Nico",
  "Olga",
  "Pablo",
  "Quinn",
  "Rosa",
  "Sami",
  "Tara",
];
const LAST = [
  "Alves",
  "Brooks",
  "Castro",
  "Diaz",
  "Evans",
  "Fischer",
  "Garcia",
  "Haddad",
  "Ito",
  "Jones",
  "Khan",
  "Lopez",
  "Moreau",
  "Novak",
  "Ortiz",
  "Patel",
  "Quist",
  "Rossi",
  "Silva",
  "Tanaka",
];
const SECTORS = [
  "Bakery",
  "Clinic",
  "Travel",
  "Books",
  "Garage",
  "Florist",
  "Gym",
  "Hotel",
  "Pharmacy",
  "Studio",
];
const pad = (n) => String(n + 1).padStart(3, "0");
const businessName = (i) => `Seed Business ${pad(i)}`;
const wabaName = (i) => `Seed ${SECTORS[i % SECTORS.length]} ${pad(i)}`;
const phoneNumber = (i) => `1555020${String(i).padStart(4, "0")}`;
const userNumber = (i) => `1555123${String(i + 100).padStart(4, "0")}`;
const userName = (i) =>
  `${FIRST[i % FIRST.length]} ${LAST[Math.floor(i / FIRST.length) % LAST.length]} ${pad(i)}`;

class HttpError extends Error {
  constructor(status, code, message) {
    super(message);
    this.status = status;
    this.code = code;
  }
}
// Meta's pending-message limit (#130429) clears as delivery progresses, so wait and retry.
async function request(path, init = {}) {
  for (let attempt = 0; ; attempt += 1) {
    try {
      return await once(path, init);
    } catch (error) {
      if (
        !(error instanceof HttpError) ||
        error.code !== 130429 ||
        attempt === 20
      )
        throw error;
      await new Promise((resolve) => setTimeout(resolve, 100 * (attempt + 1)));
    }
  }
}
async function once(path, { method = "GET", body, headers = {} } = {}) {
  const response = await fetch(base + path, {
    method,
    headers: {
      ...(body ? { "Content-Type": "application/json" } : {}),
      ...headers,
    },
    body: body ? JSON.stringify(body) : undefined,
    signal: AbortSignal.timeout(30000),
  });
  const text = await response.text();
  const value = text ? JSON.parse(text) : null;
  if (!response.ok) {
    const error = value?.error;
    throw new HttpError(
      response.status,
      error?.code,
      [error?.message, error?.error_data?.details].filter(Boolean).join(": ") ||
        `HTTP ${response.status}`,
    );
  }
  return value;
}

// Runs `work` over `items` with bounded concurrency and tallies the outcome of each.
async function run(label, items, work) {
  const tally = { label, created: 0, skipped: 0, failed: 0, errors: new Map() };
  const started = performance.now();
  let next = 0;
  async function worker() {
    while (next < items.length) {
      const item = items[next++];
      try {
        tally[(await work(item)) === "skipped" ? "skipped" : "created"] += 1;
      } catch (error) {
        tally.failed += 1;
        const key = error instanceof Error ? error.message : String(error);
        tally.errors.set(key, (tally.errors.get(key) ?? 0) + 1);
      }
    }
  }
  await Promise.all(Array.from({ length: concurrency }, worker));
  tally.seconds = (performance.now() - started) / 1000;
  const line = `${label.padEnd(22)} created ${String(tally.created).padStart(5)}  skipped ${String(tally.skipped).padStart(5)}  failed ${String(tally.failed).padStart(5)}  ${tally.seconds.toFixed(1)}s`;
  console.log(line);
  for (const [message, times] of tally.errors)
    console.log(`    ${times}× ${message}`);
  return tally;
}
const range = (n) => Array.from({ length: n }, (_, i) => i);
const state = async () => (await request("/_palomar/state")).data;

async function main() {
  for (let attempt = 0; ; attempt += 1) {
    try {
      const health = await request("/health");
      if (health?.service === "palomar") break;
    } catch (error) {
      if (attempt === 20)
        throw new Error(`Palomar is not answering at ${base}.`);
    }
    await new Promise((resolve) => setTimeout(resolve, 250));
  }
  console.log(`Seeding ${base}`);
  if (options.reset) {
    await request("/_palomar/reset", { method: "POST" });
    console.log("Reset the instance to its original seed.");
  }
  const tallies = [];
  let data = await state();

  const businesses = new Map(
    Object.values(data.businesses).map((business) => [
      business.name,
      business.id,
    ]),
  );
  tallies.push(
    await run("businesses", range(target.businesses), async (i) => {
      if (businesses.has(businessName(i))) return "skipped";
      const created = await request("/_palomar/businesses", {
        method: "POST",
        body: { name: businessName(i) },
      });
      businesses.set(businessName(i), created.data.id);
    }),
  );

  const wabas = new Map(
    Object.values(data.wabas).map((waba) => [waba.name, waba.id]),
  );
  tallies.push(
    await run("WABAs", range(target.wabas), async (i) => {
      if (wabas.has(wabaName(i))) return "skipped";
      const owner =
        businesses.get(businessName(i % Math.max(1, target.businesses))) ??
        "1000000000000000";
      const created = await request("/_palomar/wabas", {
        method: "POST",
        body: { name: wabaName(i), business_id: owner },
      });
      wabas.set(wabaName(i), created.data.id);
    }),
  );

  const numbers = new Map(
    Object.values(data.phone_numbers).map((phone) => [
      phone.display_phone_number.replace(/\D/g, ""),
      phone.id,
    ]),
  );
  tallies.push(
    await run("business numbers", range(target.phones), async (i) => {
      if (numbers.has(phoneNumber(i))) return "skipped";
      const waba = wabas.get(wabaName(i % Math.max(1, target.wabas)));
      const created = await request("/_palomar/phone_numbers", {
        method: "POST",
        body: {
          ...(waba ? { waba_id: waba } : {}),
          display_phone_number: phoneNumber(i),
          verified_name: waba
            ? wabaName(i % target.wabas)
            : `Seed Number ${pad(i)}`,
        },
      });
      numbers.set(phoneNumber(i), created.data.id);
    }),
  );

  // New numbers start deregistered; register them so they can send and receive.
  data = await state();
  const seeded = range(target.phones)
    .map((i) => numbers.get(phoneNumber(i)))
    .filter(Boolean);
  tallies.push(
    await run("registrations", seeded, async (id) => {
      if (data.phone_settings[id]?.registration === "registered")
        return "skipped";
      await request(`/v26.0/${id}/register`, {
        method: "POST",
        headers: graph,
        body: { messaging_product: "whatsapp", pin: "123456" },
      });
    }),
  );

  const users = new Set(Object.keys(data.sessions));
  tallies.push(
    await run("simulated users", range(target.users), async (i) => {
      if (users.has(userNumber(i))) return "skipped";
      await request("/_palomar/sessions", {
        method: "POST",
        body: { wa_id: userNumber(i), name: userName(i), online: true },
      });
    }),
  );

  if (target.messages > 0) {
    const phones = seeded.length ? seeded : Object.keys(data.phone_numbers);
    const people = range(target.users)
      .map(userNumber)
      .filter((wa) => wa);
    const pairs = range(target.messages).map((i) => ({
      phone: phones[(i * 7) % phones.length],
      user: people.length ? people[i % people.length] : "15551230001",
      i,
    }));
    tallies.push(
      await run("conversations", pairs, async ({ phone, user, i }) => {
        // The user writes first so the business reply falls inside the service window.
        await request(`/_palomar/sessions/${user}/messages`, {
          method: "POST",
          body: {
            phone_number_id: phone,
            type: "text",
            text: { body: `Hi, question #${i + 1}` },
          },
        });
        await request(`/v26.0/${phone}/messages`, {
          method: "POST",
          headers: graph,
          body: {
            messaging_product: "whatsapp",
            to: user,
            type: "text",
            text: { body: `Thanks for writing! Ticket ${i + 1} is open.` },
          },
        });
      }),
    );
  }

  data = await state();
  console.log(
    `\nInstance now holds ${Object.keys(data.businesses).length} businesses, ${Object.keys(data.wabas).length} WABAs, ${Object.keys(data.phone_numbers).length} numbers, ${Object.keys(data.sessions).length} users, ${data.messages.length} messages.`,
  );
  if (tallies.some((tally) => tally.failed > 0)) process.exitCode = 1;
}

main().catch((error) => {
  console.error(error instanceof Error ? error.message : error);
  process.exit(1);
});
