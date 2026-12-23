/**
 * The cases of cases.ts in a process without the globals a Lynx background thread lacks or cannot use (brief F9):
 * `without-globals.ts <base URL> <generated client>`. They are removed before the client is loaded.
 */
import { writeSync } from "node:fs";

const [baseUrl, path] = process.argv.slice(2) as [string, string];

const lacking: ReadonlyArray<readonly [object, string]> = [
  [globalThis, "URL"],
  [globalThis, "URLSearchParams"],
  [globalThis, "TextEncoder"],
  [globalThis, "TextDecoder"],
  [AbortSignal, "any"],
  [AbortSignal, "timeout"],
];
for (const [owner, name] of lacking) {
  Reflect.deleteProperty(owner, name);
  if (name in owner) throw new Error(`${name} could not be removed`);
}

// dynamic: nothing of the client may be loaded before the globals are gone, and the client's path is an argument
const { cases } = await import("./cases.ts");
const { createClient } = await import(path);
let failures = 0;
for (const [name, run] of cases)
  try {
    await run({ createClient, baseUrl });
  } catch (error) {
    failures++;
    writeSync(2, `${name}\n${error instanceof Error ? error.stack : String(error)}\n`);
  }
// written at once: `process.exit` does not wait for a buffered pipe
writeSync(1, `${cases.length - failures} cases passed\n`);
process.exit(failures === 0 ? 0 : 1);
