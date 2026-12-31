// The two searches: field, results, and showing a result in the file browser.
//
// The global one covers all remotes and is above their list. The other one is in the file
// browser and covers the shown remote. Choosing a result with the keys or the pointer
// shows its folder at once; Enter or a click also moves the focus there.

import { emitBrowserState, focusNativeWindow, rememberBrowserState, searchIndex, type SearchEntry } from "./backend.ts";
import { persistBrowserFolder } from "./browser_memory.ts";
import { loadSnapshot } from "./browser_navigation.ts";
import { applyBrowserFolderView, fileList } from "./browser_pane.ts";
import { browserState, showFolder } from "./browser_state.ts";
import { element } from "./dom.ts";
import { focusRemoteList } from "./focus.ts";
import { chromeIcon, providerIcon } from "./icons.ts";
import { hoverSelects, suppressRemoteHover } from "./remote_hover.ts";
import { renderRemoteList, selectAdjacentRemote } from "./remote_list.ts";
import { remoteById, remoteState } from "./remote_state.ts";
import { finishSearch, searchHasResults, searchIsActive, searchState, type SearchScope } from "./search_state.ts";
import { isBrowserWindow, preferences } from "./settings_state.ts";
import { scheduleNativeLayout } from "./window_size.ts";

interface SearchView {
  list: string;
  status: string;
  header: string;
  row: string;
  columns: readonly string[];
  cells(result: SearchEntry): HTMLElement[];
  noun: string;
}

const views: Record<SearchScope, SearchView> = {
  global: {
    list: "global-results", status: "global-search-status", header: "search-result-header", row: "search-result",
    columns: ["Name", "Remote"], noun: "result",
    cells(result) {
      const name = element("span", "search-result-text");
      name.append(element("span", "", result.name));
      const remote = remoteById(result.remoteId);
      const place = element("span", "search-result-remote");
      if (remote) place.append(providerIcon(remote.provider, remote.providerLabel));
      place.append(element("span", "", remote?.name || result.remoteDisplay));
      return [name, place];
    },
  },
  remote: {
    list: "remote-search-results", status: "remote-search-status", header: "remote-search-header", row: "remote-search-result",
    columns: ["Name", "Path", "Modified"], noun: "indexed result",
    cells: result => [result.name, result.parentPath || "Remote root", result.modified].map(text => element("span", "", text)),
  },
};

export function searchRow(scope: SearchScope): HTMLElement {
  const search = searchState[scope];
  const row = element("div", scope === "remote" ? "search-row browser-search" : "search-row");
  const field = element("input", "search-input");
  field.type = "search";
  field.placeholder = scope === "remote" ? "Search this remote" : "Search all remotes";
  field.value = search.query;
  field.addEventListener("input", () => {
    const wasActive = searchIsActive(scope);
    search.query = field.value;
    if (scope === "remote") localStorage.setItem("mountlet-browser-query", field.value);
    startSearch(scope);
    if (wasActive !== searchIsActive(scope)) scheduleNativeLayout(0);
  });
  field.addEventListener("keydown", event => {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      const delta = event.key === "ArrowDown" ? 1 : -1;
      if (searchHasResults(scope)) moveSearchSelection(scope, delta);
      else if (scope === "global" && !search.loading) selectAdjacentRemote(delta);
    } else if (event.key === "Enter") {
      const result = searchHasResults(scope) ? search.results[search.selected] : undefined;
      if (result) void revealSearchResult(result, true);
    } else if (event.key === "Escape") {
      if (scope === "global") focusRemoteList();
      else fileList?.focus();
    } else return;
    event.preventDefault();
  });
  row.append(chromeIcon("ui-search.svg", "search-symbol"), field, element("span", views[scope].status));
  return row;
}

let revealGeneration = 0;

async function revealSearchResult(result: SearchEntry, focusBrowser: boolean): Promise<void> {
  const generation = ++revealGeneration;
  const { remoteId, parentPath, path } = result;
  ++browserState.selectionGeneration;
  remoteState.target = remoteState.active = remoteId;
  showFolder(remoteId, parentPath);
  localStorage.setItem(`mountlet-path:${remoteId}`, parentPath);
  localStorage.setItem(`mountlet-selection:${remoteId}:${parentPath}`, path);
  localStorage.removeItem(`mountlet-selection-index:${remoteId}:${parentPath}`);
  await persistBrowserFolder(remoteId, parentPath, path, 0);
  renderRemoteList();
  if (!browserState.snapshot) await loadSnapshot();
  if (generation !== revealGeneration) return;
  applyBrowserFolderView({ keepFocus: focusBrowser, reveal: true });
  if (focusBrowser) suppressRemoteHover();
  if (isBrowserWindow) {
    await rememberBrowserState(browserState.remoteId, browserState.path);
  } else if (preferences.mode === "multiple") {
    await emitBrowserState(browserState.remoteId, browserState.path, focusBrowser);
    if (focusBrowser) await focusNativeWindow("browser");
  }
  if (focusBrowser) fileList?.focus();
  scheduleNativeLayout(0);
}

/** Searches again after a short pause, so that not each typed letter starts a search. */
export function startSearch(scope: SearchScope): void {
  const search = searchState[scope];
  window.clearTimeout(search.timer);
  const generation = ++search.generation;
  if (!searchIsActive(scope)) { finishSearch(scope, []); renderSearchResults(scope); return; }
  // Enter must not open a result of the search before.
  search.results = [];
  search.loading = true;
  renderSearchResults(scope);
  search.timer = window.setTimeout(async () => {
    const results = await searchIndex(search.query.trim(), scope === "remote" ? browserState.remoteId : null, search.limit).catch(() => null);
    if (generation !== search.generation) return;
    if (results) search.selected = 0;
    finishSearch(scope, results ?? []);
    renderSearchResults(scope);
  }, 120);
}

export function renderSearchResults(scope: SearchScope): void {
  const view = views[scope];
  const search = searchState[scope];
  const list = document.querySelector<HTMLElement>(`#${view.list}`);
  const status = document.querySelector<HTMLElement>(`.${view.status}`);
  if (!list || !status) return;
  list.classList.toggle("active", searchIsActive(scope));
  if (!searchIsActive(scope)) { list.replaceChildren(); status.textContent = ""; return; }
  const header = element("div", view.header);
  header.append(...view.columns.map(title => element("span", "", title)));
  if (search.loading) { list.replaceChildren(header); status.textContent = "Searching…"; return; }
  const shown = search.results.slice(0, search.limit);
  list.replaceChildren(header, ...shown.map((result, index) => resultRow(scope, result, index)));
  const more = search.results.length > search.limit ? "+" : "";
  status.textContent = `${shown.length}${more} ${view.noun}${shown.length === 1 ? "" : "s"}`;
}

function resultRow(scope: SearchScope, result: SearchEntry, index: number): HTMLElement {
  const row = element("button", `${views[scope].row} quality-${result.quality}${index === searchState[scope].selected ? " selected" : ""}`);
  row.type = "button";
  row.tabIndex = -1;
  row.dataset.resultIndex = String(index);
  row.append(...views[scope].cells(result));
  const preview = () => { selectResult(scope, index); void revealSearchResult(result, false); };
  row.addEventListener("pointerenter", () => { if (hoverSelects()) preview(); });
  row.addEventListener("focus", preview);
  row.addEventListener("click", () => void revealSearchResult(result, true));
  return row;
}

function selectResult(scope: SearchScope, index: number): void {
  searchState[scope].selected = index;
  document.querySelectorAll<HTMLElement>(`.${views[scope].row}`).forEach(row => {
    const selected = Number(row.dataset.resultIndex) === index;
    row.classList.toggle("selected", selected);
    if (selected) row.scrollIntoView({ block: "nearest" });
  });
}

export function moveSearchSelection(scope: SearchScope, delta: number): void {
  const { results, limit, selected } = searchState[scope];
  const count = Math.min(limit, results.length);
  if (!count) return;
  const index = Math.min(count - 1, Math.max(0, selected + delta));
  selectResult(scope, index);
  void revealSearchResult(results[index], false);
}
