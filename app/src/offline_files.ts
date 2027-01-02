// Files that are kept on this device: their sync, and what happens when a file changed
// here and in the cloud.

import { changedOfflineRemotes, clearResolvedCache, removeOfflineCopies, resolveOfflineConflict, syncOffline, unsyncedCopies, type OfflineConflict } from "./backend.ts";
import { refreshFolder } from "./browser_navigation.ts";
import { browserState } from "./browser_state.ts";
import { chooseOwned, confirmOwned, promptWizardOption, showError } from "./dialogs.ts";
import { remoteById, remoteState } from "./remote_state.ts";
import { nameList } from "./same_names.ts";
import { isBrowserWindow } from "./settings_state.ts";

/**
 * Syncs a remote, asks about conflicts, and then throws if some files could not be synced.
 * `mayAsk` is checked after the sync.
 */
export async function syncAndAsk(remoteId: string, mayAsk = () => true): Promise<void> {
  const { conflicts, failure } = await syncOffline(remoteId);
  if (mayAsk()) await resolveOfflineConflicts(remoteId, conflicts);
  if (failure) throw failure;
}

export async function synchronizeOffline(remoteId = browserState.remoteId): Promise<void> {
  if (!remoteId) return;
  try {
    await syncAndAsk(remoteId);
    await refreshFolder();
  } catch (error) { await showError("Sync cached files", error); }
}

/** Asks about each file. A file without an answer stays in conflict. */
async function resolveOfflineConflicts(remoteId: string, conflicts: readonly OfflineConflict[]): Promise<void> {
  const remote = remoteById(remoteId);
  for (const conflict of conflicts) {
    const choice = await promptWizardOption(
      "Offline file conflict",
      `${remote?.name ?? remoteId}/${conflict.path} changed both locally and in the cloud.`,
      "newer",
      false,
      [{ value: "newer", label: "Keep newer" }, { value: "older", label: "Keep older" }, { value: "keep_both", label: "Keep both" }],
    ) as "newer" | "older" | "keep_both" | null;
    if (choice) await resolveOfflineConflict(conflict, choice);
  }
}

export async function synchronizeAllOffline(): Promise<void> {
  // Deliberately sequential: rclone work stays out of the UI path and does not
  // create a process burst on machines with many configured remotes.
  for (const remote of remoteState.all) await synchronizeOffline(remote.id);
}

/**
 * Call this before copies are removed. Asks if some have edits that are not in the cloud yet,
 * until those are uploaded or given up. Resolves to false if the user canceled. The
 * parameters are those of `unsyncedCopies`.
 */
export async function settleOfflineEdits(remoteId: string | null, paths: readonly string[] | null = null, withCache = false): Promise<boolean> {
  let edits = await unsyncedCopies(remoteId, paths, withCache);
  while (edits.length) {
    const choice = await chooseOwned("Changes not in the cloud",
      `Changes in ${nameList(edits.map(edit => edit.path))} are only on this computer.`,
      ["discard", "Discard changes"], ["sync", "Sync now"]);
    if (choice !== "sync") return choice === "discard";
    let failure: unknown;
    for (const id of new Set(edits.map(edit => edit.remoteId))) await syncAndAsk(id).catch(error => { failure = error; });
    edits = await unsyncedCopies(remoteId, paths, withCache);
    // A failure with another file does not matter here.
    if (edits.length && failure) throw failure;
  }
  return true;
}

/** Without a remote, for all remotes. */
export async function removeOfflineFiles(remoteId?: string): Promise<void> {
  const message = remoteId
    ? `Remove files saved for offline use from ${remoteById(remoteId)?.name ?? remoteId}?`
    : "Remove all files explicitly saved for offline use?";
  if (!await confirmOwned("Remove offline files?", message, "Remove")) return;
  try {
    if (!await settleOfflineEdits(remoteId ?? null)) return;
    await removeOfflineCopies(remoteId);
    if (!remoteId || remoteId === browserState.remoteId) await refreshFolder();
  } catch (error) { await showError("Remove offline files", error); }
}

/** Without a remote, for all remotes. */
export async function clearCache(remoteId?: string): Promise<void> {
  const message = remoteId
    ? `Remove temporary resolved cache from ${remoteById(remoteId)?.name ?? remoteId}?`
    : "Remove all temporary resolved cache while preserving files saved for offline use?";
  if (!await confirmOwned("Clear cache?", message, "Clear")) return;
  await clearResolvedCache(remoteId);
  if (!remoteId || remoteId === browserState.remoteId) await refreshFolder();
}

let scanTimer = 0;
let scanning = false;

/** Looks every two seconds for offline files that the user has edited, and syncs them. */
export function scheduleOfflineScan(): void {
  window.clearTimeout(scanTimer);
  scanTimer = window.setTimeout(scanOfflineChanges, 2000);
}

async function scanOfflineChanges(): Promise<void> {
  if (isBrowserWindow || scanning || remoteState.pendingMounts.size || browserState.loading) { scheduleOfflineScan(); return; }
  scanning = true;
  try {
    for (const remoteId of await changedOfflineRemotes()) {
      // The files of a deleted remote can have stayed.
      if (!remoteById(remoteId)) continue;
      const generation = browserState.selectionGeneration;
      // One remote must not keep the others from being synced. It is tried again with the next scan.
      try { await syncAndAsk(remoteId); } catch { continue; }
      if (generation === browserState.selectionGeneration && remoteId === browserState.remoteId && !browserState.loading) await refreshFolder();
    }
  } catch { /* The next scan tries again. */ }
  finally { scanning = false; scheduleOfflineScan(); }
}
