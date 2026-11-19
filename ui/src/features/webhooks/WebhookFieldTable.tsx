import { Button } from "../../components/ui/Primitives";
import { useState } from "react";
import type { WebhookField } from "./api";
interface Selection {
  subscribed: boolean;
  version: string;
}
export function WebhookFieldTable({
  catalog,
  filter,
  value,
  disabled,
  edit,
  test,
}: {
  catalog: WebhookField[];
  filter: string;
  value: (field: WebhookField) => Selection;
  disabled: boolean;
  edit: (name: string, selection: Selection) => void;
  test: (name: string) => void;
}) {
  const [expanded, setExpanded] = useState(false);
  const matches = catalog.filter((field) =>
    `${field.name} ${field.description}`
      .toLowerCase()
      .includes(filter.toLowerCase()),
  );
  const supported = (field: WebhookField) =>
    field.live || field.scenarios.length > 0;
  // Unsupported fields stay reachable through the filter, and subscribed ones never hide.
  const hidden = matches.filter(
    (field) => !supported(field) && !value(field).subscribed,
  );
  const collapsed = !expanded && !filter.trim() && hidden.length > 0;
  const visible = [
    ...matches.filter(supported),
    ...matches.filter(
      (field) => !supported(field) && !(collapsed && hidden.includes(field)),
    ),
  ];
  return (
    <div className="table-scroll">
      <table>
        <caption className="sr-only">
          App-wide webhook field subscriptions and tests
        </caption>
        <thead>
          <tr>
            <th>Field</th>
            <th>Version</th>
            <th>Test</th>
            <th>Subscription</th>
          </tr>
        </thead>
        <tbody>
          {visible.map((field) => {
            const current = value(field);
            return (
              <tr key={field.name}>
                <td>
                  <code>{field.name}</code>
                  <small>{field.description}</small>
                  <span className="tag">
                    {field.live
                      ? "Live events"
                      : field.scenarios.length
                        ? "Test events only"
                        : "Not supported yet"}
                  </span>
                </td>
                <td>
                  <select
                    aria-label={`Version for ${field.name}`}
                    value={current.version}
                    disabled={disabled}
                    onChange={(event) =>
                      edit(field.name, {
                        ...current,
                        version: event.target.value,
                      })
                    }
                  >
                    {field.versions.map((version) => (
                      <option key={version}>{version}</option>
                    ))}
                  </select>
                </td>
                <td>
                  <Button
                    aria-label={`Test ${field.name}`}
                    disabled={disabled || !field.scenarios.length}
                    title={
                      field.scenarios.length
                        ? "Preview and send a signed sample"
                        : "A verified payload fixture is not implemented yet"
                    }
                    onClick={() => test(field.name)}
                  >
                    Test
                  </Button>
                </td>
                <td>
                  <label className="checkbox-row">
                    <input
                      type="checkbox"
                      aria-label={`Subscribe to ${field.name}`}
                      checked={current.subscribed}
                      disabled={disabled}
                      onChange={(event) =>
                        edit(field.name, {
                          ...current,
                          subscribed: event.target.checked,
                        })
                      }
                    />
                    {current.subscribed ? "Subscribed" : "Unsubscribed"}
                  </label>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
      {!visible.length && (
        <p className="empty">No webhook fields match this filter.</p>
      )}
      {!filter.trim() && hidden.length > 0 && (
        <div className="form-actions table-footer">
          <Button
            aria-expanded={expanded}
            onClick={() => setExpanded((value) => !value)}
          >
            {expanded
              ? "Hide fields not supported yet"
              : `Show ${hidden.length} ${hidden.length === 1 ? "field" : "fields"} not supported yet`}
          </Button>
          <small className="field-hint">
            These fields can be subscribed, but Palomar does not emit their
            events yet.
          </small>
        </div>
      )}
    </div>
  );
}
