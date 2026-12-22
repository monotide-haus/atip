/** The cases of brief F4 to F8 (cases.ts) here, and again in a process without the globals brief F9 names. */
import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { join } from "node:path";
import { cases } from "./cases.ts";
import { type GeneratedClient, generateAcmeClient, serveAcme } from "./support.ts";

let generated: GeneratedClient;
beforeAll(async () => {
  generated = await generateAcmeClient();
});
afterAll(() => generated.remove());

describe("against a served acme", () => {
  for (const [name, run] of cases)
    test(name, async () => {
      const server = serveAcme();
      try {
        await run({ createClient: generated.createClient, baseUrl: server.baseUrl });
      } finally {
        await server.stop();
      }
    });
});

test("F9: they pass without URL, URLSearchParams, TextEncoder, TextDecoder, AbortSignal.any and AbortSignal.timeout", async () => {
  const server = serveAcme();
  try {
    const child = Bun.spawn(
      [
        process.execPath,
        join(import.meta.dir, "without-globals.ts"),
        server.baseUrl,
        generated.path,
      ],
      { stdout: "pipe", stderr: "pipe" },
    );
    const [exit, stdout, stderr] = await Promise.all([
      child.exited,
      new Response(child.stdout).text(),
      new Response(child.stderr).text(),
    ]);
    expect(exit, stderr).toBe(0);
    expect(stdout).toBe(`${cases.length} cases passed\n`);
  } finally {
    await server.stop();
  }
}, 30_000);
