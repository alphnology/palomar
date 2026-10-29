import { Button } from "../../components/ui/Primitives";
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
  const visible = catalog.filter((field) =>
    `${field.name} ${field.description}`
      .toLowerCase()
      .includes(filter.toLowerCase()),
  );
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
                        ? "Synthetic test only"
                        : "Not implemented"}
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
    </div>
  );
}
