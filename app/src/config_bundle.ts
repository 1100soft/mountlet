// Export, import and sync of the configuration as one file.
//
// A bundle contains cloud credentials. Without a password it is not encrypted, so each
// way out of the device asks first.

import { configSyncStatus, exportConfigBundle, importConfigBundle, loadAppSettings, pickConfigBundlePath, pullConfigSync, pushConfigSync } from "./backend.ts";
import { confirmOwned, promptOwned, promptWizardOption, showError } from "./dialogs.ts";
import { showToast } from "./dom.ts";
import { settingsState } from "./settings_state.ts";

let syncStatus = { localChanged: false, remoteChanged: false };
let syncStatusCheckedAt = 0;
let syncStatusPending: Promise<typeof syncStatus> | null = null;

/** Whether this device or the synced copy has changes. Asks the remote at most every 30 s. */
export function currentConfigSyncStatus(): Promise<typeof syncStatus> {
  if (Date.now() - syncStatusCheckedAt < 30_000) return Promise.resolve(syncStatus);
  syncStatusPending ??= configSyncStatus().then(status => {
    syncStatus = status;
    syncStatusCheckedAt = Date.now();
    return status;
  }).finally(() => { syncStatusPending = null; });
  return syncStatusPending;
}

/** `null` means canceled, and an empty text means no password. */
async function bundlePassword(title: string, confirm = false): Promise<string | null> {
  const first = await promptWizardOption(title, "Bundle password. Leave blank for an unencrypted bundle.", "", true, []);
  if (first === null || !confirm || !first) return first;
  const second = await promptWizardOption("Confirm bundle password", "Enter the same password again.", "", true, []);
  if (second === null) return null;
  if (first !== second) { await showError("Config bundle", "The passwords did not match."); return null; }
  return first;
}

const backupNote = (backup: string | null) => backup ? ` Backup: ${backup}` : "";

export async function exportBundle(): Promise<void> {
  const destination = await pickConfigBundlePath(true, "config.mountlet")
    || await promptOwned("Export Mountlet config bundle", "Destination path", "~/mountlet-config.mountlet");
  if (!destination) return;
  const password = await bundlePassword("Export bundle password", true);
  if (password === null) return;
  if (!password && !await confirmOwned("Export without password?", "This bundle contains cloud credentials and will not be encrypted. Continue?", "Export")) return;
  try { showToast(`Exported to ${await exportConfigBundle(destination, password)}.`); }
  catch (error) { await showError("Export config", error); }
}

/** `replaced` runs after the configuration of this device was replaced. */
export async function importBundle(replaced: () => Promise<void>): Promise<void> {
  const source = await pickConfigBundlePath(false, "config.mountlet")
    || await promptOwned("Import Mountlet config bundle", "Bundle path", "~/mountlet-config.mountlet");
  if (!source || !await confirmOwned("Import Mountlet config?", "Replace this device's shared Mountlet and rclone settings? Mountlet will first create a restorable backup.", "Import")) return;
  const password = await bundlePassword("Import bundle password");
  if (password === null) return;
  try {
    const backup = await importConfigBundle(source, password);
    await replaced();
    showToast(`Imported configuration.${backupNote(backup)}`);
  } catch (error) { await showError("Import config", error); }
}

async function syncRemoteIsSet(): Promise<boolean> {
  settingsState.saved ??= await loadAppSettings();
  if (settingsState.saved.configSyncRemote) return true;
  showToast("Set a config sync remote in App configuration first.");
  return false;
}

function configIsInSync(): void {
  syncStatusCheckedAt = 0;
  document.querySelectorAll(".sync-dirty").forEach(button => button.classList.remove("sync-dirty"));
}

export async function pushConfiguration(): Promise<void> {
  if (!await syncRemoteIsSet()) return;
  const password = await bundlePassword("Sync bundle password", true);
  if (password === null) return;
  if (!password && !await confirmOwned("Sync without password?", "The remote bundle contains cloud credentials and will not be encrypted. Continue?", "Push")) return;
  try {
    await pushConfigSync(password);
    showToast("Configuration pushed to the sync location.");
    configIsInSync();
  } catch (error) { await showError("Push config", error); }
}

/** `replaced` runs after the configuration of this device was replaced. */
export async function pullConfiguration(replaced: () => Promise<void>): Promise<void> {
  if (!await syncRemoteIsSet()) return;
  if (!await confirmOwned("Pull synced config?", "Replace this device's shared Mountlet and rclone settings? A backup will be created first.", "Pull")) return;
  const password = await bundlePassword("Sync bundle password");
  if (password === null) return;
  try {
    const backup = await pullConfigSync(password);
    await replaced();
    showToast(`Configuration pulled.${backupNote(backup)}`);
    configIsInSync();
  } catch (error) { await showError("Pull config", error); }
}
