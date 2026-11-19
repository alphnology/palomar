import { Fragment, useState } from "react";
import type { LiveModel } from "../../state/model";
import type { FiredFault, RequestLog } from "../../lib/protocol/types";
import { CopyButton } from "../../components/ui/Primitives";
import { Link, portalHref } from "../../app/router";
import { DEFAULT_WABA } from "../../state/accounts";

// Graph edges hang off either a business phone number or a WABA; app subscriptions hang
// off the app. A bare node such as `/{version}/{id}` stays generic because it can be media,
// a template, a phone, or a WABA.
const RESOURCE_BY_EDGE: Record<string, string> = {
  messages: "{phone}",
  media: "{phone}",
  register: "{phone}",
  deregister: "{phone}",
  request_code: "{phone}",
  verify_code: "{phone}",
  whatsapp_business_profile: "{phone}",
  block_users: "{phone}",
  message_qrdls: "{phone}",
  message_templates: "{waba}",
  phone_numbers: "{waba}",
  subscribed_apps: "{waba}",
  subscriptions: "{app}",
};

// The server logs route templates only; filling in the known edge and its resource kind
// keeps rows readable without logging raw IDs.
export function displayRoute(request: RequestLog): string {
  if (!request.edge) return request.route;
  return request.route
    .replace("{edge}", request.edge)
    .replace("{id}", RESOURCE_BY_EDGE[request.edge] ?? "{id}");
}

function requestTime(request: RequestLog): string {
  return request.timestamp
    ? new Date(Number(request.timestamp) * 1000).toLocaleTimeString()
    : "—";
}

/** Reads a fired rule back the way the Faults page describes it. */
export function faultSummary(fault: FiredFault, code?: number): string {
  const target = fault.recipient ? `to ${fault.recipient}` : "to anyone";
  const error = code === undefined ? "" : `, error ${code}`;
  return `${fault.message_type} messages ${target}${error}`;
}

/** Account rules live on that account's Faults page; instance-wide ones in Settings. */
function faultHref(fault: FiredFault, request: RequestLog): string {
  return fault.waba_id
    ? portalHref(fault.waba_id, "faults")
    : portalHref(request.waba_id ?? DEFAULT_WABA, "settings");
}

/** Marks a request that failed only because a fault rule told it to. */
export function FaultHint({ request }: { request: RequestLog }) {
  const { fault } = request;
  if (!fault) return null;
  return (
    <p className="fault-hint">
      Failed by fault rule: {faultSummary(fault, request.error?.code)}.{" "}
      <Link href={faultHref(fault, request)}>
        {fault.waba_id ? "See fault rules" : "See instance fault rules"}
      </Link>
    </p>
  );
}

/** The expanded view of one logged request: everything the log keeps, ready to copy. */
export function RequestDetails({ request }: { request: RequestLog }) {
  const summary = `${request.method} ${displayRoute(request)} → ${request.status}`;
  return (
    <div className="request-details">
      <dl>
        <dt>Request</dt>
        <dd>
          <code>{summary}</code>
        </dd>
        <dt>Route template</dt>
        <dd>
          <code>{request.route}</code>
        </dd>
        <dt>Request ID</dt>
        <dd>
          <code>{request.id}</code>{" "}
          <CopyButton value={request.id} label="Copy request ID" />
        </dd>
        {request.waba_id && (
          <>
            <dt>WABA</dt>
            <dd>
              <code>{request.waba_id}</code>
            </dd>
          </>
        )}
        <dt>Completed</dt>
        <dd>{requestTime(request)}</dd>
      </dl>
      {request.error && (
        <>
          <div className="table-heading">
            <h3>Graph error</h3>
            <CopyButton
              value={JSON.stringify(request.error, null, 2)}
              label="Copy error"
            />
          </div>
          <pre>{JSON.stringify(request.error, null, 2)}</pre>
          <FaultHint request={request} />
        </>
      )}
      <p className="muted">
        The log keeps route templates, never raw URLs, queries, or bodies,
        because they can carry credentials. The request ID matches the
        response&apos;s <code>fbtrace_id</code> and <code>x-request-id</code>.
      </p>
    </div>
  );
}
export function RequestTable({ model }: { model: LiveModel }) {
  const [filter, setFilter] = useState("");
  const [failures, setFailures] = useState(false);
  const [expanded, setExpanded] = useState<string | null>(null);
  const requests = model.requests.filter(
    (request) =>
      (!failures || request.status >= 400) &&
      `${request.method} ${displayRoute(request)} ${request.status} ${request.error?.message ?? ""} ${request.error?.details ?? ""} ${request.fault ? "fault rule" : ""}`
        .toLowerCase()
        .includes(filter.toLowerCase()),
  );
  return (
    <section className="panel request-panel">
      <div className="panel-heading">
        <div>
          <h2>Requests</h2>
          <p className="muted">
            Completed requests · newest first · credentials omitted
          </p>
        </div>
      </div>
      <div className="form-grid">
        <label>
          Filter requests
          <input
            value={filter}
            onChange={(event) => setFilter(event.target.value)}
            placeholder="Method, route, status, or error"
          />
        </label>
        <label className="checkbox-label">
          <input
            type="checkbox"
            checked={failures}
            onChange={(event) => setFailures(event.target.checked)}
          />
          Failed requests only
        </label>
      </div>
      <div className="table-scroll">
        <table>
          <caption className="sr-only">Recent completed API requests</caption>
          <thead>
            <tr>
              <th>
                <span className="sr-only">Details</span>
              </th>
              <th>Time</th>
              <th>Method</th>
              <th>Route</th>
              <th>Status</th>
              <th>Request ID</th>
            </tr>
          </thead>
          <tbody>
            {[...requests].reverse().map((request) => (
              <Fragment key={request.id}>
                <tr className={request.error ? "has-error" : ""}>
                  <td>
                    <button
                      type="button"
                      className="row-toggle"
                      aria-expanded={expanded === request.id}
                      aria-controls={
                        expanded === request.id
                          ? `request-${request.id}`
                          : undefined
                      }
                      aria-label={`Details for ${request.method} ${displayRoute(request)}, ${request.id}`}
                      onClick={() =>
                        setExpanded(expanded === request.id ? null : request.id)
                      }
                    />
                  </td>
                  <td>{requestTime(request)}</td>
                  <td>
                    <span className="method">{request.method}</span>
                  </td>
                  <td>
                    <code>{displayRoute(request)}</code>
                  </td>
                  <td>
                    <span
                      className={`http-status ${request.status >= 400 ? "failure" : ""}`}
                    >
                      {request.status}
                    </span>
                  </td>
                  <td className="muted">
                    <code>{request.id}</code>
                  </td>
                </tr>
                {request.error && (
                  <tr className="request-error">
                    <td />
                    <td colSpan={5}>
                      <strong>{request.error.message}</strong>{" "}
                      {request.error.details}
                      <FaultHint request={request} />
                    </td>
                  </tr>
                )}
                {expanded === request.id && (
                  <tr className="request-detail" id={`request-${request.id}`}>
                    <td />
                    <td colSpan={5}>
                      <RequestDetails request={request} />
                    </td>
                  </tr>
                )}
              </Fragment>
            ))}
          </tbody>
        </table>
      </div>
      {model.requests.length > 0 && requests.length === 0 && (
        <p className="empty">No requests match this filter.</p>
      )}
      {model.requests.length === 0 && (
        <p className="empty">
          Requests will appear here as you use the emulator.
        </p>
      )}
    </section>
  );
}
