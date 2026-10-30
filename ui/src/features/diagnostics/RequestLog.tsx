import { Fragment, useState } from "react";
import type { LiveModel } from "../../state/model";
import type { RequestLog } from "../../lib/protocol/types";

// The server logs route templates only; filling in the known edge keeps rows readable.
export function displayRoute(request: RequestLog): string {
  return request.edge
    ? request.route.replace("{edge}", request.edge)
    : request.route;
}
export function RequestTable({ model }: { model: LiveModel }) {
  const [filter, setFilter] = useState("");
  const [failures, setFailures] = useState(false);
  const requests = model.requests.filter(
    (request) =>
      (!failures || request.status >= 400) &&
      `${request.method} ${displayRoute(request)} ${request.status} ${request.error?.message ?? ""} ${request.error?.details ?? ""}`
        .toLowerCase()
        .includes(filter.toLowerCase()),
  );
  return (
    <section className="panel request-panel">
      <div className="panel-heading">
        <div>
          <h2>API activity</h2>
          <p className="muted">
            Completed requests · newest first · credentials omitted
          </p>
        </div>
        <span className="tag">LIVE FEED</span>
      </div>
      <div className="form-grid">
        <label>
          Filter API activity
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
                    {request.timestamp
                      ? new Date(
                          Number(request.timestamp) * 1000,
                        ).toLocaleTimeString()
                      : "—"}
                  </td>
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
                    <td colSpan={5}>
                      <strong>{request.error.message}</strong>{" "}
                      {request.error.details}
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
