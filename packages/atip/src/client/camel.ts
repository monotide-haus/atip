/**
 * A kebab-case word of an operation id (ATIP-0018 1.1) in camel case: `work-items` is `workItems`. The generator names
 * the members of a client with it and the runtime makes them with it, so the two never disagree.
 */
export const camel = (word: string): string =>
  word.replace(/-([a-z0-9])/g, (_, first: string) => first.toUpperCase());
