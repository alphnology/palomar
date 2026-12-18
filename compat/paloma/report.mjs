import { randomUUID } from "node:crypto";
import { mkdir, rename, rm, writeFile } from "node:fs/promises";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export async function saveReport(
  report,
  path = process.env.PALOMAR_COMPAT_REPORT ??
    fileURLToPath(
      new URL(
        "../../local/tmp/reports/client-compatibility-result.json",
        import.meta.url,
      ),
    ),
) {
  const target = resolve(path);
  const temporary = `${target}.${randomUUID()}.tmp`;
  await mkdir(dirname(target), { recursive: true });
  try {
    await writeFile(temporary, JSON.stringify(report, null, 2) + "\n", {
      mode: 0o600,
      flag: "wx",
    });
    await rename(temporary, target);
  } finally {
    await rm(temporary, { force: true });
  }
  return target;
}
