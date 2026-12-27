/**
 * Near names for a refusal's `suggestions` (ATIP-0002 1.1): the candidates a mistyped word most likely meant, nearest first.
 * The parser suggests commands and options with it, `schema` commands and codes, `skills show` guides.
 */

/** Levenshtein distance, for suggestions. */
export const distance = (a: string, b: string): number => {
  const row = Array.from({ length: b.length + 1 }, (_, i) => i);
  for (let i = 1; i <= a.length; i++) {
    let previous = row[0] ?? 0;
    row[0] = i;
    for (let j = 1; j <= b.length; j++) {
      const current = row[j] ?? 0;
      row[j] = Math.min(
        current + 1,
        (row[j - 1] ?? 0) + 1,
        previous + (a[i - 1] === b[j - 1] ? 0 : 1),
      );
      previous = current;
    }
  }
  return row[b.length] ?? 0;
};

/**
 * The nearest candidates (ATIP-0002 1 `suggestions`): of those within distance 2 (or sharing a prefix of 3+ characters),
 * the ones at the smallest distance, in candidate order; a destructive command only within 1, so a typo is not
 * steered to an act, and never one that shares no character with the received word (`-x` is not near `id`). The distance is computed only where it can be within the bound: a candidate the received word
 * begins is as far as the characters it adds, and one whose length differs by more than 2 is never near, so a long
 * received word costs nothing.
 */
export const suggest = (
  received: string,
  candidates: ReadonlyArray<string>,
  destructive: ReadonlySet<string> = new Set(),
): ReadonlyArray<string> => {
  const close: Array<{ readonly candidate: string; readonly d: number }> = [];
  for (const candidate of candidates) {
    const bound = Math.min(destructive.has(candidate) ? 1 : 2, received.length - 1);
    if (received.length >= 3 && candidate.startsWith(received))
      close.push({ candidate, d: candidate.length - received.length });
    else if (Math.abs(candidate.length - received.length) <= bound) {
      const d = distance(received, candidate);
      if (d <= bound) close.push({ candidate, d });
    }
  }
  const nearest = Math.min(...close.map(({ d }) => d));
  return close.filter(({ d }) => d === nearest).map(({ candidate }) => candidate);
};
