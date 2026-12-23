/** The cases of cases.ts here, and again in a process without the globals and the code building it names. */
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

test("F9: they pass without URL, URLSearchParams, TextEncoder, TextDecoder, AbortSignal.any, AbortSignal.timeout, eval and Function", async () => {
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
