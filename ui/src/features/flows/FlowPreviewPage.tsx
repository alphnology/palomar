import { useEffect, useState } from "react";
import { readJson, request } from "../../lib/api/client";
import { FlowPlayer } from "./FlowPlayer";
import { examples, readDefinition } from "./runtime";

interface Previewed {
  name: string;
  asset: string | null;
  expires_at: number;
}

function previewed(value: unknown): value is Previewed {
  return (
    typeof value === "object" &&
    value !== null &&
    typeof (value as Previewed).name === "string" &&
    ((value as Previewed).asset === null ||
      typeof (value as Previewed).asset === "string") &&
    typeof (value as Previewed).expires_at === "number"
  );
}

/** The page a Flow's Graph `preview_url` opens: its first screen, with example data. */
export function FlowPreviewPage({
  flow,
  token,
}: {
  flow: string;
  token: string;
}) {
  const [result, setResult] = useState<Previewed | string | null>(null);
  useEffect(() => {
    const controller = new AbortController();
    const query = new URLSearchParams({ token }).toString();
    void request(
      `/_palomar/flows/${encodeURIComponent(flow)}/preview?${query}`,
      {
        signal: controller.signal,
      },
    )
      .then(readJson)
      .then((value) => {
        if (controller.signal.aborted) return;
        setResult(
          previewed(value)
            ? value
            : "The emulator returned an invalid preview.",
        );
      })
      .catch((error: unknown) => {
        if (!controller.signal.aborted)
          setResult(
            error instanceof Error
              ? error.message
              : "Could not open the preview.",
          );
      });
    return () => controller.abort();
  }, [flow, token]);
  let body;
  if (result === null) body = <p className="muted">Loading preview…</p>;
  else if (typeof result === "string")
    body = (
      <p className="notice error" role="alert">
        {result}
      </p>
    );
  else if (result.asset === null)
    body = (
      <p className="notice" role="status">
        This Flow has no Flow JSON yet, so there is nothing to preview.
      </p>
    );
  else {
    try {
      const definition = readDefinition(result.asset);
      const first = definition.screens[0]!;
      body = (
        <FlowPlayer
          key={result.asset}
          definition={definition}
          start={first.id}
          data={examples(first)}
          complete={() => true}
        />
      );
    } catch (error) {
      body = (
        <p className="notice error" role="alert">
          {error instanceof Error
            ? error.message
            : "This definition cannot be previewed."}
        </p>
      );
    }
  }
  return (
    <main className="panel flow-preview-page">
      <h1>
        {typeof result === "object" && result ? result.name : "Flow preview"}
      </h1>
      <p className="muted">
        Local Flow preview
        {typeof result === "object" && result
          ? ` · link expires ${new Date(result.expires_at * 1000).toISOString()}`
          : ""}
      </p>
      {body}
    </main>
  );
}
