// Which remote and folder the file browser shows, and loading it.
//
// A remote that was shown before appears at once from memory, and its folder is then
// loaded again. The user may choose something else meanwhile, so each step after an
// `await` first checks that its remote or folder is still wanted.

import { detectRemoteCacheChanges, emitBrowserState, invalidateFolder, listFolder, rememberBrowserState, syncOffline } from "./backend.ts";
import { persistBrowserFolder, persistBrowserPath, rememberedFolderPath, syncBrowserMemory } from "./browser_memory.ts";
import { applyBrowserFolderView, setBrowserProblem } from "./browser_pane.ts";
import { browserState, forgetFolder, isShown, rememberFolder, showFolder } from "./browser_state.ts";
import { fileListHasFocus, scheduleNativeLayout, scheduleSearch, updateRemoteCardState } from "./main.ts";
import { parentPath, type FolderSnapshot } from "./model.ts";
import { resolveOfflineConflicts } from "./offline_files.ts";
import { remoteById, remoteState } from "./remote_state.ts";
import { searchIsActive, searchState } from "./search_state.ts";
import { isBrowserWindow, preferences, settingsState } from "./settings_state.ts";

let selectionRequest: Promise<void> = Promise.resolve();

/** The latest choice of a remote; resolves when its folder is shown. */
export const currentSelection = (): Promise<void> => selectionRequest;

/** A preview shows the remote without making it the active one. */
export function selectRemote(remoteId: string, preview = false): Promise<void> {
  const remote = remoteById(remoteId);
  if (!preview && remote?.googleGroup) localStorage.setItem(`mountlet-google-service:${remote.googleGroup}`, remoteId);
  if (!preview) remoteState.active = remoteId;
  const targetChanged = Boolean(remoteId && remoteId !== remoteState.target);
  if (targetChanged) remoteState.target = remoteId;
  // Change the highlight in place: replacing hovered cards generates synthetic
  // pointer/focus transitions and can turn a preview into a selection.
  document.querySelectorAll<HTMLElement>(".remote-card").forEach(updateRemoteCardState);
  if (!remoteId) return Promise.resolve();
  if (targetChanged) selectionRequest = displayRemote(remoteId, ++browserState.selectionGeneration);
  return selectionRequest;
}

async function displayRemote(remoteId: string, generation: number): Promise<void> {
  await syncBrowserMemory();
  if (generation !== browserState.selectionGeneration) return;
  ++browserState.requestGeneration;
  const path = rememberedFolderPath(remoteId);
  showFolder(remoteId, path);
  searchShownRemote();
  if (preferences.mode === "single") applyBrowserFolderView({ reveal: true });
  else await emitBrowserState(remoteId, path);
  if (generation !== browserState.selectionGeneration) return;
  scheduleNativeLayout(0);
  scheduleFolderPoll();
  await loadSnapshot();
  if (generation !== browserState.selectionGeneration || !isShown(remoteId, path)) return;
  localStorage.setItem(`mountlet-path:${remoteId}`, path);
  await persistBrowserPath(remoteId, path);
  if (preferences.mode === "multiple") await emitBrowserState(browserState.remoteId, browserState.path);
  else applyBrowserFolderView({ reveal: true });
  scheduleNativeLayout(0);
}

/** Repeats the search in the browser for the remote that is shown now. */
export function searchShownRemote(): void {
  if (!searchIsActive("remote")) return;
  searchState.remote.loading = true;
  searchState.remote.results = [];
  scheduleSearch("remote");
}

/** Tells the other window which folder is shown. */
export async function shareShownFolder(): Promise<void> {
  if (isBrowserWindow) await rememberBrowserState(browserState.remoteId, browserState.path);
  else if (preferences.mode === "multiple") await emitBrowserState(browserState.remoteId, browserState.path);
}

export async function navigate(path: string): Promise<void> {
  const { remoteId, path: previousPath } = browserState;
  if (!remoteId) return;
  const keepFocus = fileListHasFocus();
  showFolder(remoteId, path);
  localStorage.setItem(`mountlet-path:${remoteId}`, path);
  // Going up selects the folder that was left.
  if (previousPath && path === parentPath(previousPath)) await persistBrowserFolder(remoteId, path, previousPath, 0);
  else await persistBrowserPath(remoteId, path);
  applyBrowserFolderView({ keepFocus, reveal: true });
  await loadSnapshot();
  applyBrowserFolderView({ keepFocus, reveal: true });
  await shareShownFolder();
  scheduleNativeLayout(0);
  scheduleFolderPoll();
}

export async function refreshFolder(): Promise<void> {
  if (!browserState.remoteId) return;
  const keepFocus = fileListHasFocus();
  forgetFolder(browserState.remoteId, browserState.path);
  await invalidateFolder(browserState.remoteId, browserState.path);
  browserState.loading = true;
  browserState.error = "";
  applyBrowserFolderView({ keepFocus, reveal: false });
  await loadSnapshot();
  applyBrowserFolderView({ keepFocus, reveal: true });
  await shareShownFolder();
  scheduleNativeLayout(0);
}

/** Loads the folder that is shown. The caller draws the result. */
export async function loadSnapshot(): Promise<void> {
  const generation = ++browserState.requestGeneration;
  browserState.loading = true;
  browserState.error = "";
  try {
    const result = await listFolder(browserState.remoteId, browserState.path);
    if (generation !== browserState.requestGeneration || !isShown(result.remoteId, result.path)) return;
    browserState.snapshot = result;
    rememberFolder(result);
    if (!isBrowserWindow) scheduleCacheCheck(result, generation);
  } catch (error) {
    if (generation === browserState.requestGeneration) setBrowserProblem(error);
  } finally {
    if (generation === browserState.requestGeneration) browserState.loading = false;
  }
}

let cacheCheckTimer = 0;

/** Looks whether files that are kept on this device have changed in the cloud, and syncs them. */
function scheduleCacheCheck(result: FolderSnapshot, generation: number): void {
  window.clearTimeout(cacheCheckTimer);
  cacheCheckTimer = window.setTimeout(async () => {
    if (generation !== browserState.requestGeneration || browserState.loading || !isShown(result.remoteId, result.path)) return;
    try {
      const changed = await detectRemoteCacheChanges(result.remoteId, result.entries);
      if (!changed.length || generation !== browserState.requestGeneration) return;
      const conflicts = await syncOffline(result.remoteId);
      if (generation === browserState.requestGeneration) await resolveOfflineConflicts(result.remoteId, conflicts);
      await detectRemoteCacheChanges(result.remoteId, result.entries, true);
    } catch { /* Remote cache verification is retried by the next folder poll. */ }
  }, 500);
}

let pollTimer = 0;

export function stopFolderPoll(): void {
  window.clearTimeout(pollTimer);
}

/** Checks the shown folder regularly. The native side reports a change by an event. */
export function scheduleFolderPoll(): void {
  stopFolderPoll();
  if (!isBrowserWindow && preferences.mode === "multiple") return;
  const seconds = settingsState.saved?.remoteCheckInterval ?? 30;
  const { remoteId, path } = browserState;
  if (seconds <= 0 || !remoteId) return;
  pollTimer = window.setTimeout(async () => {
    if (!isShown(remoteId, path) || browserState.loading || remoteState.needSignIn.has(remoteId)) { scheduleFolderPoll(); return; }
    try {
      await listFolder(remoteId, path);
    } catch (error) {
      if (isShown(remoteId, path)) {
        setBrowserProblem(error);
        applyBrowserFolderView({ reveal: false });
      }
    } finally {
      if (isShown(remoteId, path)) scheduleFolderPoll();
    }
  }, Math.max(1, seconds) * 1000);
}
