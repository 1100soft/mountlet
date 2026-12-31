// Draws the file browser: title, path, search, buttons, list and status.
//
// `renderBrowserOnly` builds the pane anew. `applyBrowserFolderView` changes the pane that
// is there, which keeps the focus and the scroll position; it is the usual way.

import { openMountedFolder, rememberSelection, setDetachedBrowser } from "./backend.ts";
import { persistBrowserFolder, rememberedFolderSelection } from "./browser_memory.ts";
import { navigate, refreshFolder } from "./browser_navigation.ts";
import { browserState, fileColumns, shownRemote } from "./browser_state.ts";
import { showContextMenu } from "./context_menu.ts";
import { element } from "./dom.ts";
import { copyFiles, cutFiles, deleteFiles, dropEntries, FILE_BUTTONS, fileMenu, makeFolder, newFileMenu, openEntry, pasteFiles, rename, renameFile, updateFileActionButtons } from "./file_actions.ts";
import { fileDragEnded, fileDragStarted } from "./file_drag.ts";
import { VirtualFileList, type FileListActions } from "./file_list.ts";
import { showRcloneOutput } from "./help_dialogs.ts";
import { actionIcon, chromeIcon, providerIcon } from "./icons.ts";
import { directionPointsToMain, fileListHasFocus, focusRemoteList, focusSearchField, moveRemoteSearchSelection, previewRemoteSearchResult, render, renderRemoteSearchResults, scheduleNativeLayout, scheduleSearch, syncFocusChrome } from "./main.ts";
import { parentPath, type FileEntry } from "./model.ts";
import { clearCache, removeOfflineFiles, synchronizeOffline } from "./offline_files.ts";
import { describeRemoteFailure } from "./remote_auth.ts";
import { changeRemoteMount, switchService } from "./remote_mount.ts";
import { cardServices, remoteState } from "./remote_state.ts";
import { searchHasResults, searchIsActive, searchState } from "./search_state.ts";
import { isBrowserWindow, isShortcut, preferences } from "./settings_state.ts";
import { updateBrowserSignIn } from "./sign_in_panel.ts";

const DRAG_TYPE = "application/x-mountlet-entries";
const nameOrder = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });

/** The list on the page. It exists shortly after its pane, and is replaced with it. */
export let fileList: VirtualFileList | null = null;

window.addEventListener("resize", () => fileList?.paint());

/** Shows an error of the shown remote below the list. */
export function setBrowserProblem(error: unknown): void {
  const failure = describeRemoteFailure(error);
  browserState.error = failure.silent ? "" : failure.message;
  if (failure.signIn && browserState.remoteId) remoteState.needSignIn.add(browserState.remoteId);
}

function shownTitle(): string {
  const remote = shownRemote();
  return remote ? `${remote.name} (${remote.providerLabel})` : "File browser";
}

function fillBrowserStatus(status: HTMLElement): void {
  status.classList.toggle("error", Boolean(browserState.error));
  const text = browserState.error || (browserState.loading ? "Checking cloud changes…" : browserState.snapshot ? `${browserState.snapshot.entries.length} items` : "Select a remote");
  status.replaceChildren(element("span", "browser-status-text", text));
}

function button(symbol: string, name: string, action: () => unknown): HTMLButtonElement {
  const result = actionIcon(symbol, name);
  result.addEventListener("click", () => void action());
  return result;
}

function titleBar(): HTMLElement {
  const remote = shownRemote();
  const title = element("div", "browser-title");
  title.append(element("strong", "", shownTitle()));
  if (remote?.googleGroup) {
    const services = element("span", "google-service-toggle");
    services.setAttribute("role", "group");
    services.setAttribute("aria-label", remote.provider === "iclouddrive" ? "iCloud service" : "Google service");
    for (const service of cardServices(remote)) {
      const choose = element("button", "icon-button");
      choose.type = "button";
      choose.title = service.providerLabel;
      choose.setAttribute("aria-label", service.providerLabel);
      choose.setAttribute("aria-pressed", String(service.id === remote.id));
      choose.append(providerIcon(service.provider, service.providerLabel));
      choose.addEventListener("click", () => void switchService(service));
      services.append(choose);
    }
    title.append(services);
  }
  const mount = element("span", `mount-toggle ${remote?.mounted ? "on" : ""}`);
  mount.append(element("span", "mount-toggle-knob"));
  if (remote) mount.addEventListener("click", () => void changeRemoteMount(remote.id));
  const close = button("×", "Close file browser", () => setDetachedBrowser(false));
  close.hidden = preferences.mode !== "multiple";
  title.append(
    mount,
    button("⇄", "Sync cached files for this remote", () => synchronizeOffline(remote?.id)),
    button("⌫", "Remove offline files for this remote", () => remote && removeOfflineFiles(remote.id)),
    button("⌫", "Clear resolved cache for this remote", () => remote && clearCache(remote.id)),
    button("▤", "Show rclone output", showRcloneOutput),
    close,
  );
  return title;
}

function pathBar(): HTMLElement {
  const bar = element("div", "path-bar");
  const up = button("↑", "Parent folder", () => navigate(parentPath(browserState.path)));
  up.dataset.browserNav = "up";
  const root = button("⌂", "Remote root", () => navigate(""));
  root.dataset.browserNav = "root";
  up.disabled = root.disabled = !browserState.path;
  const openMounted = button("▰", "Open mounted folder", async () => {
    try { await openMountedFolder(browserState.remoteId, browserState.path); }
    catch (error) { setBrowserProblem(error); renderBrowserOnly(); }
  });
  bar.append(up, root, element("span", "path-text", browserState.path || "Remote root"), button("↻", "Refresh folder", refreshFolder), openMounted);
  return bar;
}

function searchRow(): HTMLElement {
  const row = element("div", "search-row browser-search");
  const field = element("input", "search-input");
  field.type = "search";
  field.placeholder = "Search this remote";
  field.value = searchState.remote.query;
  field.addEventListener("input", () => {
    const wasActive = searchIsActive("remote");
    searchState.remote.query = field.value;
    localStorage.setItem("mountlet-browser-query", field.value);
    searchState.remote.loading = searchIsActive("remote");
    renderRemoteSearchResults();
    scheduleSearch("remote");
    if (wasActive !== searchIsActive("remote")) scheduleNativeLayout(0);
  });
  field.addEventListener("keydown", event => {
    if (event.key === "ArrowDown") moveRemoteSearchSelection(1);
    else if (event.key === "ArrowUp") moveRemoteSearchSelection(-1);
    else if (event.key === "Enter") {
      const result = searchHasResults("remote") ? searchState.remote.results[searchState.remote.selected] : undefined;
      if (result) void previewRemoteSearchResult(result, true);
    } else if (event.key === "Escape") fileList?.focus();
    else return;
    event.preventDefault();
  });
  row.append(chromeIcon("ui-search.svg", "search-symbol"), field, element("span", "remote-search-status"));
  return row;
}

function fileButtons(): HTMLElement {
  const bar = element("div", "file-actions");
  for (const [symbol, name, action] of [...FILE_BUTTONS, ["↻", "Sync", () => void synchronizeOffline()] as const]) {
    const item = button(symbol, name, action);
    item.dataset.action = name;
    bar.append(item);
  }
  return bar;
}

function columnHeader(): HTMLElement {
  const header = element("div", "file-header");
  const update: Array<() => void> = [];
  for (const [column, label] of fileColumns) {
    const heading = element("button", "file-sort-button");
    heading.type = "button";
    const indicator = element("span", "file-sort-indicator");
    indicator.setAttribute("aria-hidden", "true");
    heading.append(label, indicator);
    heading.addEventListener("click", () => {
      browserState.sortAscending = column !== browserState.sortColumn || !browserState.sortAscending;
      browserState.sortColumn = column;
      update.forEach(show => show());
      updateVisibleEntries(true, true);
    });
    update.push(() => {
      const active = column === browserState.sortColumn;
      const { sortAscending } = browserState;
      heading.setAttribute("aria-label", active ? `${label}, sorted ${sortAscending ? "ascending" : "descending"}` : `Sort by ${label}`);
      indicator.textContent = active ? (sortAscending ? "▲" : "▼") : "";
    });
    header.append(heading);
  }
  update.forEach(show => show());
  return header;
}

/** Remembers the chosen file, for the next time that this folder is shown. */
function rememberChosenFile(entry: FileEntry): void {
  if (!browserState.snapshot) return;
  const { remoteId, path, entries } = browserState.snapshot;
  const index = entries.indexOf(entry);
  const selectedIndex = Math.max(0, index);
  browserState.snapshot = { ...browserState.snapshot, selectedIndex };
  localStorage.setItem(`mountlet-selection:${remoteId}:${path}`, entry.path);
  localStorage.setItem(`mountlet-selection-index:${remoteId}:${path}`, String(index));
  rememberSelection(remoteId, path, selectedIndex, entry.path);
  void persistBrowserFolder(remoteId, path, entry.path, selectedIndex);
}

const listActions: FileListActions = {
  chosen: rememberChosenFile,
  selectionChanged: updateFileActionButtons,
  open: entry => void openEntry(entry),
  rename,
  menu: (event, entry) => showContextMenu(event, fileMenu(entry)),
  dragStarted(entries, event) {
    fileDragStarted(entries);
    event.dataTransfer!.effectAllowed = "copyMove";
    event.dataTransfer!.setData(DRAG_TYPE, JSON.stringify(entries.map(({ remoteId, path }) => ({ remoteId, path }))));
  },
  dragEnded: fileDragEnded,
};

/** Files that are dropped on a folder go into it, and others into the shown folder. */
function acceptDrops(viewport: HTMLElement): void {
  const folderRow = (event: DragEvent) => (event.target as Element | null)?.closest<HTMLElement>('.file-row[data-entry-directory="true"]') ?? null;
  const highlight = (row: HTMLElement | null) => viewport.querySelectorAll(".drop-target").forEach(item => item !== row && item.classList.remove("drop-target"));
  viewport.addEventListener("dragover", event => {
    if (!event.dataTransfer?.types.includes(DRAG_TYPE)) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = event.ctrlKey ? "copy" : "move";
    const row = folderRow(event);
    highlight(row);
    row?.classList.add("drop-target");
  });
  viewport.addEventListener("dragleave", () => highlight(null));
  viewport.addEventListener("drop", event => {
    const payload = event.dataTransfer?.getData(DRAG_TYPE) || "";
    if (!payload) return;
    event.preventDefault();
    highlight(null);
    void dropEntries(payload, folderRow(event)?.dataset.entryPath ?? browserState.path, !event.ctrlKey);
  });
}

function handleListKey(event: KeyboardEvent, list: VirtualFileList): void {
  event.stopPropagation();
  const move = (index: number, extend = false) => list.select(index, extend);
  const on = (action: string) => isShortcut(event, action);
  if (on("browser_switch_pane")) { if (directionPointsToMain(event.key)) focusRemoteList(); }
  else if (event.key === "ArrowDown") move(list.currentIndex() + 1, event.shiftKey);
  else if (event.key === "ArrowUp") move(list.currentIndex() - 1, event.shiftKey);
  else if (on("common_next")) move(list.currentIndex() + 1);
  else if (on("common_previous")) move(list.currentIndex() - 1);
  else if (on("browser_first_last")) move(event.key === "Home" ? 0 : Number.MAX_SAFE_INTEGER);
  else if (on("browser_page")) move(list.currentIndex() + (event.key === "PageDown" ? 1 : -1) * list.pageSize());
  else if (on("browser_parent")) void navigate(parentPath(browserState.path));
  else if (on("browser_root")) void navigate("");
  else if (on("browser_refresh")) void refreshFolder();
  else if (on("browser_rename")) renameFile();
  else if (on("browser_copy")) copyFiles();
  else if (on("browser_select_all")) list.selectAll();
  else if (on("browser_cut")) cutFiles();
  else if (on("browser_paste")) pasteFiles();
  else if (on("browser_delete")) deleteFiles();
  else if (on("browser_new_folder")) makeFolder();
  else if (on("browser_open_folder")) void openMountedFolder(browserState.remoteId, browserState.path);
  else if (on("browser_open")) { const current = list.current(); if (current) void openEntry(current); }
  else if (on("common_escape")) focusRemoteList();
  else if (on("common_search")) { if (!focusSearchField("remote")) return; }
  else return;
  event.preventDefault();
}

export function renderBrowserPane(): HTMLElement {
  const pane = element("section", "browser-pane");
  pane.id = "browser-pane";
  pane.dataset.remoteId = browserState.remoteId;
  const remote = shownRemote();
  const results = element("div", "remote-search-results");
  results.id = "remote-search-results";
  const viewport = element("div", "file-viewport");
  viewport.tabIndex = 0;
  viewport.setAttribute("role", "listbox");
  viewport.setAttribute("aria-label", remote ? `Files in ${remote.name}` : "Files");
  viewport.setAttribute("aria-multiselectable", "true");
  viewport.addEventListener("contextmenu", event => showContextMenu(event, [newFileMenu()]));
  acceptDrops(viewport);
  const status = element("div", "browser-status");
  fillBrowserStatus(status);
  pane.append(titleBar(), pathBar(), searchRow(), results, fileButtons(), columnHeader(), viewport, status);
  updateBrowserSignIn(pane);
  // The list measures itself, so it must wait until the caller has put the pane on the page.
  queueMicrotask(() => {
    const list = new VirtualFileList(viewport, listActions);
    fileList = list;
    updateVisibleEntries(true);
    renderRemoteSearchResults();
    viewport.addEventListener("keydown", event => handleListKey(event, list));
  });
  return pane;
}

/** Sorts the files and puts them in the list. */
export function updateVisibleEntries(reveal = false, preserveSelection = false): void {
  const { snapshot, sortColumn } = browserState;
  if (!fileList || !snapshot) { fileList?.setEntries([]); return; }
  const remembered = rememberedFolderSelection(snapshot.remoteId, snapshot.path);
  const selectedPaths = preserveSelection ? new Set(fileList.selectedEntries().map(entry => entry.path)) : undefined;
  const current = preserveSelection ? fileList.current()?.path : undefined;
  const path = current || remembered.path || snapshot.entries[snapshot.selectedIndex]?.path || "";
  const direction = browserState.sortAscending ? 1 : -1;
  const entries = [...snapshot.entries].sort((left, right) => {
    if (left.isDir !== right.isDir) return left.isDir ? -1 : 1;
    const byName = nameOrder.compare(left.name, right.name);
    if (sortColumn === "name") return direction * byName;
    // Folder listings supply fixed-width ISO dates. Keep unknown dates last.
    if (sortColumn === "modified" && Boolean(left.modified) !== Boolean(right.modified)) return left.modified ? -1 : 1;
    const order = sortColumn === "size" ? left.size - right.size : left.modified.localeCompare(right.modified);
    return direction * order || byName;
  });
  fileList.setEntries(entries, remembered.index, path, reveal, selectedPaths);
}

/** Shows the current folder in the existing pane, or in a new one if the remote is another. */
export function applyBrowserFolderView(options: { keepFocus?: boolean; reveal?: boolean } = {}): void {
  const pane = document.querySelector<HTMLElement>("#browser-pane");
  if (!pane || pane.dataset.remoteId !== browserState.remoteId) {
    if (!pane && isBrowserWindow) render();
    else renderBrowserOnly();
    if (options.keepFocus) queueMicrotask(() => fileList?.focus());
    return;
  }
  pane.querySelector(".browser-title strong")!.textContent = shownTitle();
  pane.querySelector(".path-text")!.textContent = browserState.path || "Remote root";
  pane.querySelectorAll<HTMLButtonElement>("[data-browser-nav]").forEach(item => { item.disabled = !browserState.path; });
  fillBrowserStatus(pane.querySelector<HTMLElement>(".browser-status")!);
  updateBrowserSignIn(pane);
  updateVisibleEntries(options.reveal ?? true);
  renderRemoteSearchResults();
  if (options.keepFocus) fileList?.focus();
}

/** Builds the pane anew. The list keeps the focus if it had it. */
export function renderBrowserOnly(): void {
  const keepFocus = fileListHasFocus();
  document.querySelector("#browser-pane")?.replaceWith(renderBrowserPane());
  if (keepFocus) queueMicrotask(() => fileList?.focus());
  syncFocusChrome();
}
