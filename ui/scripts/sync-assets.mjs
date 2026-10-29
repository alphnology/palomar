// Branding and bundled fonts remain canonical in the repository's assets directory.
import { copyFile, mkdir } from "node:fs/promises";

const destination = new URL("../public/", import.meta.url);
const files = [
  "palomar-wordmark.svg",
  "palomar-favicon.svg",
  "fonts/inter-latin.woff2",
  "fonts/jetbrains-mono-latin.woff2",
  "fonts/OFL.txt",
];
await mkdir(new URL("fonts/", destination), { recursive: true });
for (const name of files) {
  await copyFile(
    new URL(`../../assets/${name}`, import.meta.url),
    new URL(name, destination),
  );
}
