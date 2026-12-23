/**
 * The cases of cases.ts in a process without the globals a Lynx background thread lacks or cannot use (brief F9), and
 * where no code can be built at run time (brief F7): `without-globals.ts <base URL> <generated client>`. Both are taken
 * away before the client is loaded.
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

const forbidden = (): never => {
  throw new EvalError("code was built at run time");
};
// `Function` stays what functions are instances of, and builds nothing, however it is reached
const inert = new Proxy(Function, { apply: forbidden, construct: forbidden });
Reflect.set(Function.prototype, "constructor", inert);
Reflect.set(globalThis, "Function", inert);
Reflect.set(globalThis, "eval", forbidden);
for (const build of [
  // oxlint-disable-next-line no-eval -- the call that has to be refused
  () => eval("1"),
  () => new Function("return 1"),
  () => (() => {}).constructor("return 1"),
]) {
  let built = true;
  try {
    build();
  } catch (error) {
    built = !(error instanceof EvalError);
  }
  if (built) throw new Error(`code can still be built: ${build}`);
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
