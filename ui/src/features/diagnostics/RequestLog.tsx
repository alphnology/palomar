import { useState } from "react";
import type { LiveModel } from "../../state/model";
export function RequestTable({ model }: { model: LiveModel }) {
  const [filter, setFilter] = useState("");
  const requests = model.requests.filter((request) =>
    `${request.method} ${request.edge ?? ""} ${request.route} ${request.status}`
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
      <label>
        Filter API activity
        <input
          value={filter}
          onChange={(event) => setFilter(event.target.value)}
          placeholder="Method, edge, route, or status"
        />
      </label>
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
              <tr key={request.id}>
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
                  <code>{request.route}</code>
                  {request.edge && <small>{request.edge}</small>}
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
            ))}
          </tbody>
        </table>
      </div>
      {model.requests.length === 0 && (
        <p className="empty">
          Requests will appear here as you use the emulator.
        </p>
      )}
    </section>
  );
}
