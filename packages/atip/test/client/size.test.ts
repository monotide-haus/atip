/**
 * What an app ships for the reference tool (brief F9): the generated client with the runtime imports no module by name,
 * so neither `effect`, `zod` nor a Node module, and stays under 4,096 B gzipped.
 */
import { expect, test } from "bun:test";
import { generateAcmeClient } from "./support.ts";

test("the bundle of the generated client holds only the client, under 4,096 B gzipped", async () => {
  const { path, remove } = await generateAcmeClient();
  try {
    const imported: Array<string> = [];
    const built = await Bun.build({
      entrypoints: [path],
      minify: true,
      target: "browser",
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
    const bundle = await built.outputs[0]!.text();
    expect(imported.filter((specifier) => !/^[./]/.test(specifier))).toEqual([]);
    // the routes are in it: what is measured is the whole client
    expect(bundle).toContain("/v1/members/{id}");
    expect(Bun.gzipSync(Buffer.from(bundle), { level: 9 }).length).toBeLessThan(4096);
  } finally {
    await remove();
  }
});
