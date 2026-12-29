/** The status of each condition is the one the registry of ATIP-0014 Table T3 gives it. */
import { expect, test } from "bun:test";
import registry from "../../../spec/registries/http-status.json" with { type: "json" };
import { CONDITION_STATUS } from "../src/index.ts";

test.each(Object.entries(CONDITION_STATUS))(
  "%s is answered %i in ATIP-0014 Table T3",
  (condition, status) => {
    const statuses = registry.rows
      .filter(({ data }) => data.outcome.includes(`\`${condition}\``))
      .map(({ data }) => Number.parseInt(String(data.status), 10));
    expect(statuses).toContain(status);
  },
);
