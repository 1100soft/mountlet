// The two searches: `global` over all remotes, `remote` in the one that is shown.

import type { SearchEntry } from "./backend.ts";

export type SearchScope = "global" | "remote";

const newSearch = (query: string, limit: number) => ({
  query,
  results: [] as readonly SearchEntry[],
  loading: false,
  /** Index of the highlighted result. */
  selected: 0,
  /** How many results are shown. */
  limit,
  timer: 0,
  /** Counts searches, so that a late answer to an earlier one is ignored. */
  generation: 0,
});

export const searchState = {
  global: newSearch("", 80),
  remote: newSearch(localStorage.getItem("mountlet-browser-query") || "", 50),
};

export function searchIsActive(scope: SearchScope): boolean {
  return Boolean(searchState[scope].query.trim());
}

export function searchHasResults(scope: SearchScope): boolean {
  return searchIsActive(scope) && searchState[scope].results.length > 0;
}

/** Sets the outcome of the latest search. */
export function finishSearch(scope: SearchScope, results: readonly SearchEntry[]): void {
  Object.assign(searchState[scope], { results, loading: false });
}
