// Files that are kept on this device: their sync, and what happens when a file changed
// here and in the cloud.

import { changedOfflineRemotes, clearResolvedCache, removeOfflineCopies, resolveOfflineConflict, syncOffline, type OfflineConflict } from "./backend.ts";
import { refreshFolder } from "./browser_navigation.ts";
import { browserState } from "./browser_state.ts";
import { confirmOwned, promptWizardOption, showError } from "./dialogs.ts";
import { remoteById, remoteState } from "./remote_state.ts";
import { isBrowserWindow } from "./settings_state.ts";

export async function synchronizeOffline(remoteId = browserState.remoteId): Promise<void> {
  if (!remoteId) return;
  try {
    await resolveOfflineConflicts(remoteId, await syncOffline(remoteId));
    await refreshFolder();
  } catch (error) { await showError("Sync cached files", error); }
}

/** Asks about each file. A file without an answer stays in conflict. */
export async function resolveOfflineConflicts(remoteId: string, conflicts: readonly OfflineConflict[]): Promise<void> {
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

/** Without a remote, for all remotes. */
export async function removeOfflineFiles(remoteId?: string): Promise<void> {
  const message = remoteId
    ? `Remove files saved for offline use from ${remoteById(remoteId)?.name ?? remoteId}?`
    : "Remove all files explicitly saved for offline use?";
  if (!await confirmOwned("Remove offline files?", message, "Remove")) return;
  await removeOfflineCopies(remoteId);
  if (!remoteId || remoteId === browserState.remoteId) await refreshFolder();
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
      const generation = browserState.selectionGeneration;
      await resolveOfflineConflicts(remoteId, await syncOffline(remoteId));
      if (generation === browserState.selectionGeneration && remoteId === browserState.remoteId && !browserState.loading) await refreshFolder();
    }
  } catch { /* Background reconciliation retries after the next local scan. */ }
  finally { scanning = false; scheduleOfflineScan(); }
}
