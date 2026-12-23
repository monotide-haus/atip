/**
 * `@monotide/atip/validate`: validation against the atip/2 wire shapes (`Wire`, whose verdicts are the published
 * schemas'), for a tool's test suite. Each function returns why its value is not of the shape, one line per problem (`/pointer
 * message`), or nothing when it is.
 */
import { Wire, wireProblems } from "./wire/index.ts";

/** Why a document is not an atip/2 envelope (empty: it is one). */
export const envelopeProblems = (document: unknown): ReadonlyArray<string> =>
  wireProblems(Wire.envelope, document);

/** Why a `schema` answer (its whole envelope) is not an atip/2 self-description (empty: it is one). */
export const schemaAnswerProblems = (document: unknown): ReadonlyArray<string> =>
  wireProblems(Wire.schemaAnswer, document);

/** Why a line is not an atip/2 stream line (empty: it is one). */
export const streamLineProblems = (line: unknown): ReadonlyArray<string> =>
  wireProblems(Wire.streamLine, line);

/** Why a `skills.get` answer's `data` is not an atip/2 guide (empty: it is one). */
export const guideProblems = (data: unknown): ReadonlyArray<string> =>
  wireProblems(Wire.guide, data);

/** Why a CLI batch answer's `data` is not an atip/2 batch report (empty: it is one). */
export const batchReportProblems = (data: unknown): ReadonlyArray<string> =>
  wireProblems(Wire.batchReport, data);

/** Why a row is not an atip/2 error registry entry (empty: it is one). */
export const registryEntryProblems = (row: unknown): ReadonlyArray<string> =>
  wireProblems(Wire.registryEntry, row);

/** Why a row is not an atip/2 warning registry entry (empty: it is one). */
export const warningEntryProblems = (row: unknown): ReadonlyArray<string> =>
  wireProblems(Wire.warningEntry, row);
