import { TokenField } from "../../components/ui/TokenField";
import { registrationLabel } from "./labels";
import { Button, PAGE_SIZE, ShowMore } from "../../components/ui/Primitives";
import { useCredential } from "../../state/credentials";
import { request as fetch } from "../../lib/api/client";
import { AddBusinessNumber } from "./AddBusinessNumber";
import { PhoneContacts } from "./PhoneContacts";
import { DisplayNameSettings } from "./DisplayName";
import { AutomationEditor } from "./AutomationEditor";
import { Fragment, useState } from "react";
import type { FormEvent, ReactNode } from "react";
import type {
  BusinessProfile,
  PhoneNumber,
  PhoneSettings,
  Snapshot,
} from "../../protocol";
import { Form } from "../../components/ui/Form";

const verticals = [
  "OTHER",
  "AUTO",
  "BEAUTY",
  "APPAREL",
  "EDU",
  "ENTERTAIN",
  "EVENT_PLAN",
  "FINANCE",
  "GROCERY",
  "GOVT",
  "HOTEL",
  "HEALTH",
  "NONPROFIT",
  "PROF_SERVICES",
  "RETAIL",
  "TRAVEL",
  "RESTAURANT",
  "ALCOHOL",
  "ONLINE_GAMBLING",
  "PHYSICAL_GAMBLING",
  "OTC_DRUGS",
];

async function postPhone(
  id: string,
  edge: string,
  token: string,
  body: unknown,
  method = "POST",
) {
  await fetch(`/v26.0/${id}${edge ? `/${edge}` : ""}`, {
    method,
    headers: {
      Authorization: `Bearer ${token}`,
      "Content-Type": "application/json",
    },
    body: JSON.stringify(body),
    signal: AbortSignal.timeout(10000),
  });
}

export function PhonePanel({
  state,
  connected,
}: {
  state: Snapshot | null;
  connected: boolean;
}) {
  const phones = Object.values(state?.data.phone_numbers ?? {});
  const card = (phone: PhoneNumber) => {
    const settings = state?.data.phone_settings[phone.id];
    return state && settings ? (
      <PhoneCard
        key={phone.id}
        phone={phone}
        settings={settings}
        users={state.data.blocked_users[phone.id] ?? []}
        codes={Object.values(state.data.qr_codes).filter(
          (code) => code.phone_number_id === phone.id,
        )}
        connected={connected}
      />
    ) : null;
  };
  return (
    <section className="panel quick-send">
      <div className="panel-heading">
        <h2>Business numbers</h2>
      </div>
      <AddBusinessNumber connected={connected} wabaId={state?.data.waba_id} />
      {!state ? (
        <p className="empty">Waiting for business numbers…</p>
      ) : phones.length <= CARD_LIMIT ? (
        phones.map(card)
      ) : (
        <PhoneTable state={state} phones={phones} card={card} />
      )}
    </section>
  );
}

/** A few numbers read best as full cards; more become a searchable table. */
export const CARD_LIMIT = 5;

/** One row per number; Manage opens that number's full card in place. */
function PhoneTable({
  state,
  phones,
  card,
}: {
  state: Snapshot;
  phones: PhoneNumber[];
  card: (phone: PhoneNumber) => ReactNode;
}) {
  const [search, setSearch] = useState("");
  const [limit, setLimit] = useState(PAGE_SIZE);
  const [open, setOpen] = useState<string | null>(null);
  const query = search.trim().toLowerCase();
  const digits = query.replace(/\D/g, "");
  const listed = phones.filter(
    (phone) =>
      `${phone.verified_name} ${phone.display_phone_number} ${phone.id}`
        .toLowerCase()
        .includes(query) ||
      (digits.length > 0 &&
        phone.display_phone_number.replace(/\D/g, "").includes(digits)),
  );
  return (
    <div className="phone-table request-panel">
      <label className="account-search">
        Filter business numbers
        <input
          type="search"
          placeholder="Name, number, or ID"
          value={search}
          onChange={(event) => {
            setSearch(event.target.value);
            setLimit(PAGE_SIZE);
          }}
        />
      </label>
      <div className="table-scroll">
        <table>
          <caption className="sr-only">
            Business numbers of this account
          </caption>
          <thead>
            <tr>
              <th>
                <span className="sr-only">Manage</span>
              </th>
              <th>Number</th>
              <th>Name</th>
              <th>Registration</th>
              <th>Phone number ID</th>
            </tr>
          </thead>
          <tbody>
            {listed.slice(0, limit).map((phone) => {
              const settings = state.data.phone_settings[phone.id];
              const expanded = open === phone.id;
              return (
                <Fragment key={phone.id}>
                  <tr>
                    <td>
                      <button
                        type="button"
                        className="row-toggle"
                        aria-expanded={expanded}
                        aria-controls={
                          expanded ? `phone-${phone.id}` : undefined
                        }
                        aria-label={`Manage ${phone.verified_name} · ${phone.display_phone_number}`}
                        onClick={() => setOpen(expanded ? null : phone.id)}
                      />
                    </td>
                    <td>{phone.display_phone_number}</td>
                    <td>{phone.verified_name}</td>
                    <td>{registrationLabel(settings)}</td>
                    <td className="muted">
                      <code>{phone.id}</code>
                    </td>
                  </tr>
                  {expanded && (
                    <tr className="request-detail" id={`phone-${phone.id}`}>
                      <td colSpan={5}>{card(phone)}</td>
                    </tr>
                  )}
                </Fragment>
              );
            })}
          </tbody>
        </table>
      </div>
      <ShowMore
        shown={Math.min(limit, listed.length)}
        total={listed.length}
        noun="numbers"
        onMore={() => setLimit(limit + PAGE_SIZE)}
      />
      {query && listed.length === 0 && (
        <p className="empty">No numbers match “{search.trim()}”.</p>
      )}
    </div>
  );
}

function PhoneCard({
  phone,
  settings,
  connected,
  users,
  codes,
}: {
  users: string[];
  codes: import("../../protocol").QrCode[];
  phone: PhoneNumber;
  settings: PhoneSettings;
  connected: boolean;
}) {
  const [token] = useCredential(phone.waba_id);
  const [pin, setPin] = useState("");
  const [code, setCode] = useState("123456");
  const [pending, setPending] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  async function run(
    edge: string,
    body: unknown,
    success: string,
    method = "POST",
  ): Promise<boolean> {
    setPending(true);
    setNotice(null);
    setError(null);
    try {
      await postPhone(phone.id, edge, token, body, method);
      setNotice(success);
      return true;
    } catch (error) {
      setError(
        error instanceof Error
          ? error.message
          : "Could not reach the emulator.",
      );
      return false;
    } finally {
      setPending(false);
    }
  }
  async function withPin(edge: string) {
    if (
      await run(
        edge,
        {
          pin,
          ...(edge === "register" ? { messaging_product: "whatsapp" } : {}),
        },
        edge ? "Phone registered." : "Two-step PIN updated.",
      )
    )
      setPin("");
  }
  const disabled = !connected || pending;
  return (
    <div className="phone-settings">
      <h3>
        {phone.verified_name} · {phone.display_phone_number}
      </h3>
      <p className="muted">
        {settings.registration === "registered" ? "Registered" : "Deregistered"}{" "}
        ·{" "}
        {settings.verification.status === "verified"
          ? "Number verified"
          : settings.verification.status === "unverified"
            ? "Number not verified"
            : "Verification code requested"}{" "}
        · Two-step verification{" "}
        {settings.two_step_enabled ? "enabled" : "not set"}
      </p>
      <p className="muted">
        Deregistering stops new messaging actions. Previously accepted
        deliveries continue.
      </p>
      <TokenField waba={phone.waba_id} disabled={disabled} />
      <div className="send-fields">
        <label>
          Six-digit PIN
          <input
            type="password"
            inputMode="numeric"
            autoComplete="new-password"
            pattern="[0-9]{6}"
            maxLength={6}
            value={pin}
            onChange={(event) => setPin(event.target.value)}
            disabled={disabled}
          />
        </label>
      </div>
      <div className="phone-actions">
        <Button
          disabled={disabled || !/^[0-9]{6}$/.test(pin)}
          onClick={() => void withPin("register")}
        >
          Register number
        </Button>
        <Button
          disabled={disabled || !/^[0-9]{6}$/.test(pin)}
          onClick={() => void withPin("")}
        >
          Set two-step PIN
        </Button>
        <Button
          disabled={disabled || settings.registration === "deregistered"}
          onClick={() =>
            void run(
              "deregister",
              {},
              "Phone deregistered. Register it again to resume messaging.",
            )
          }
        >
          Deregister number
        </Button>
        {!/^[0-9]{6}$/.test(pin) && !disabled && (
          <small className="field-hint">
            Enter a six-digit PIN to register or set two-step verification.
          </small>
        )}
      </div>
      <details className="disclosure">
        <summary>Simulate phone verification</summary>
        <p className="muted">
          No SMS or voice call is sent. Request a code, then verify with 123456
          within ten minutes.
        </p>
        <Button
          disabled={disabled}
          onClick={() =>
            void run(
              "request_code",
              { code_method: "SMS", language: "en" },
              "Verification requested. The emulator code is 123456.",
            )
          }
        >
          Request verification code
        </Button>
        <label>
          Verification code
          <input
            inputMode="numeric"
            maxLength={6}
            pattern="[0-9]{6}"
            value={code}
            onChange={(event) => setCode(event.target.value)}
            disabled={disabled}
          />
        </label>
        <Button
          disabled={
            disabled ||
            settings.verification.status !== "code_requested" ||
            !/^[0-9]{6}$/.test(code)
          }
          onClick={() => void run("verify_code", { code }, "Number verified.")}
        >
          Verify code
        </Button>
      </details>
      <DisplayNameSettings
        phone={phone}
        settings={settings}
        disabled={disabled}
        run={run}
      />
      <ProfileEditor
        profile={settings.profile}
        disabled={disabled}
        save={(patch) =>
          run(
            "whatsapp_business_profile",
            { messaging_product: "whatsapp", ...patch },
            "Business profile saved.",
          )
        }
      />
      <AutomationEditor
        automation={settings.conversational_automation}
        disabled={disabled}
        save={(body) =>
          run(
            "conversational_automation",
            body,
            "Ice breakers and commands saved.",
          )
        }
      />
      <PhoneContacts
        users={users}
        codes={codes}
        disabled={disabled}
        run={run}
      />
      {error && (
        <p className="notice error" role="alert">
          {error}
        </p>
      )}
      {notice && (
        <p className="notice success" role="status">
          {notice}
        </p>
      )}
    </div>
  );
}

type Editable =
  "about" | "address" | "description" | "email" | "vertical" | "websites";
function ProfileEditor({
  profile,
  disabled,
  save,
}: {
  profile: BusinessProfile;
  disabled: boolean;
  save: (patch: Record<string, unknown>) => Promise<boolean>;
}) {
  const [changes, setChanges] = useState<Partial<Record<Editable, string>>>({});
  function value(key: Editable): string {
    return (
      changes[key] ??
      (key === "websites" ? profile.websites.join("\n") : profile[key])
    );
  }
  function change(key: Editable, text: string) {
    setChanges((current) => ({ ...current, [key]: text }));
  }
  async function submit(event: FormEvent) {
    event.preventDefault();
    const patch: Record<string, unknown> = { ...changes };
    if (changes.websites !== undefined)
      patch.websites = changes.websites
        .split("\n")
        .map((url) => url.trim())
        .filter(Boolean);
    if (await save(patch)) setChanges({});
  }
  const dirty = Object.keys(changes).length > 0;
  return (
    <details className="disclosure">
      <summary>Edit business profile</summary>
      <Form onSubmit={(event) => void submit(event)}>
        <div className="send-fields">
          <label>
            About
            <input
              required
              maxLength={139}
              value={value("about")}
              onChange={(event) => change("about", event.target.value)}
              disabled={disabled}
            />
          </label>
          <label>
            Address
            <input
              maxLength={256}
              value={value("address")}
              onChange={(event) => change("address", event.target.value)}
              disabled={disabled}
            />
          </label>
          <label>
            Email
            <input
              type="email"
              maxLength={128}
              value={value("email")}
              onChange={(event) => change("email", event.target.value)}
              disabled={disabled}
            />
          </label>
          <label>
            Business category
            <select
              value={value("vertical")}
              onChange={(event) => change("vertical", event.target.value)}
              disabled={disabled}
            >
              {verticals.map((value) => (
                <option key={value}>{value}</option>
              ))}
            </select>
          </label>
        </div>
        <label>
          Description
          <textarea
            maxLength={256}
            value={value("description")}
            onChange={(event) => change("description", event.target.value)}
            disabled={disabled}
          />
        </label>
        <label>
          Websites (up to two, one HTTP(S) URL per line)
          <textarea
            value={value("websites")}
            onChange={(event) => change("websites", event.target.value)}
            disabled={disabled}
          />
        </label>
        <p className="muted">
          Only edited fields are saved. Profile pictures are not yet supported.
        </p>
        <div className="phone-actions">
          <Button variant="primary" disabled={disabled || !dirty}>
            Save profile
          </Button>
          <Button
            type="button"
            disabled={disabled || !dirty}
            onClick={() => setChanges({})}
          >
            Discard edits
          </Button>
        </div>
      </Form>
    </details>
  );
}
