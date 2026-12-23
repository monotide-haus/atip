/**
 * What an app ships for the reference tool. Without decoders (brief F2) it is the generated client with the runtime: it
 * imports no module by name, so neither `effect`, `zod` nor a Node module, and stays under 4,096 B gzipped. The decoders
 * are a file of their own that imports Effect and nothing else by name; what they weigh beyond it is printed (brief F7).
 */
import { expect, test } from "bun:test";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { decoderSource } from "../../src/generate/index.ts";
import { acmeCatalog, generateAcmeClient } from "./support.ts";

/** `entry` bundled for a browser with `external` left out: the text, its gzipped size and what was imported by name. */
const bundled = async (entry: string, external: Array<string> = []) => {
  const imported: Array<string> = [];
  const built = await Bun.build({
    entrypoints: [entry],
    minify: true,
    target: "browser",
    external,
    plugins: [
      {
        name: "imports",
        setup(build) {
          build.onResolve({ filter: /.*/ }, (args) => {
            imported.push(args.path);
            return undefined;
          });
        },
      },
    ],
  });
  const text = await built.outputs[0]!.text();
  return {
    text,
    size: Bun.gzipSync(Buffer.from(text), { level: 9 }).length,
    named: imported.filter((specifier) => !/^[./]/.test(specifier)),
  };
};

test("the bundle of the generated client holds only the client, under 4,096 B gzipped", async () => {
  const { path, remove } = await generateAcmeClient();
  try {
    const { text, size, named } = await bundled(path);
    expect(named).toEqual([]);
    // the routes are in it: what is measured is the whole client
    expect(text).toContain("/v1/members/{id}");
    expect(size).toBeLessThan(4096);
  } finally {
    await remove();
  }
});

test("the decoders of the reference tool import Effect alone; their size beyond it is printed", async () => {
  const directory = await mkdtemp(join(tmpdir(), "atip-decoders-"));
  try {
    const path = join(directory, "decoders.ts");
    await writeFile(path, decoderSource(await acmeCatalog()));
    const { size, named } = await bundled(path, ["effect", "effect/*"]);
    expect(named.filter((specifier) => !/^effect(\/|$)/.test(specifier))).toEqual([]);
    console.log(`the decoders of acme beyond effect: ${size} B gzipped`);
  } finally {
    await rm(directory, { recursive: true, force: true });
  }
});
