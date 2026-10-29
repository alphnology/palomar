import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { Choices, FileDropzone, formatBytes, singleFile } from "./Primitives";

it("accepts exactly one dropped or chosen file", () => {
  const first = new File(["hello"], "hello.txt", { type: "text/plain" });
  const second = new File(["{}"], "data.json", { type: "application/json" });
  expect(singleFile(null)).toBeNull();
  expect(singleFile([])).toBeNull();
  expect(singleFile([first])).toEqual({ file: first });
  expect(singleFile([first, second])).toEqual({
    error: "Drop one file at a time.",
  });
});

it("formats file sizes for the dropzone summary", () => {
  expect(formatBytes(0)).toBe("0 B");
  expect(formatBytes(1023)).toBe("1023 B");
  expect(formatBytes(1536)).toBe("1.5 KB");
  expect(formatBytes(250 * 1024)).toBe("250 KB");
  expect(formatBytes(5 * 1024 * 1024)).toBe("5.0 MB");
});

it("keeps a labelled native file input inside the dropzone", () => {
  const empty = renderToStaticMarkup(
    createElement(FileDropzone, {
      label: "File",
      file: null,
      disabled: false,
      onFile: () => undefined,
    }),
  );
  expect(empty).toContain('type="file"');
  expect(empty).toContain('aria-label="File"');
  expect(empty).toContain("Drop a file here");
  const chosen = renderToStaticMarkup(
    createElement(FileDropzone, {
      label: "File",
      file: new File(["<b>"], "<report>.txt", { type: "text/plain" }),
      disabled: true,
      onFile: () => undefined,
    }),
  );
  expect(chosen).toContain("&lt;report&gt;.txt");
  expect(chosen).toContain("3 B · text/plain");
  expect(chosen).toContain('aria-label="Remove &lt;report&gt;.txt"');
  expect(chosen).toContain("is-disabled");
});

it("renders choices as one labelled radio group with empty and missing states", () => {
  const render = (props: Partial<Parameters<typeof Choices>[0]>) =>
    renderToStaticMarkup(
      createElement(Choices, {
        label: "Uploaded media",
        choices: [
          { value: "a", title: "a.txt", detail: "text/plain", meta: "+1 555" },
          { value: "b", title: "<b>.png", detail: "image/png" },
        ],
        value: "a",
        onChange: () => undefined,
        ...props,
      }),
    );
  const html = render({});
  expect(html).toContain("<legend");
  expect(html.match(/type="radio"/g)).toHaveLength(2);
  expect(html).toContain('checked="" value="a"');
  expect(html).toContain("&lt;b&gt;.png");
  expect(render({ choices: [], empty: "No uploads yet." })).toContain(
    "No uploads yet.",
  );
  expect(
    render({ value: "gone", missing: "The selected file is gone." }),
  ).toContain("The selected file is gone.");
});
