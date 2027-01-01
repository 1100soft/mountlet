// The events from the native side and from the other window, and what each one does.

import { showAppSettings, showShortcuts } from "./app_settings.ts";
import { applyPreferences } from "./appearance.ts";
import {
    clearResolvedCache, listenBrowserAuthStarted, listenBrowserState, listenFolderUpdated, listenGoogleService, listenNativeFileDrop,
    listenRemoteAttention, listenRemoteAuthenticated, listenRemoteUsageDirty, listenRestoreKeyboardFocus, listenTrayAnchor, listenTrayCommand,
    listenUiPreferences, listFolder, listRemotes, openConfigBackupFolder, openMountedFolder, openRemoteWeb, type SharedBrowserState,
} from "./backend.ts";
import { rememberedFolderPath, syncBrowserMemory } from "./browser_memory.ts";
import { loadSnapshot, refreshFolder, searchShownRemote, selectRemote } from "./browser_navigation.ts";
import { applyBrowserFolderView, fileList } from "./browser_pane.ts";
import { browserState, isShown, rememberFolder, showFolder } from "./browser_state.ts";
import { exportBundle, importBundle } from "./config_bundle.ts";
import { uploadDroppedFiles } from "./file_drag.ts";
import { fileListHasFocus, windowGotFocus } from "./focus.ts";
import { reportBug, showAbout } from "./help_dialogs.ts";
import { openLicense } from "./license_gate.ts";
import type { Remote } from "./model.ts";
import { clearCache, removeOfflineFiles, synchronizeAllOffline, synchronizeOffline } from "./offline_files.ts";
import { render } from "./page.ts";
import { changeRemoteMount, refreshRemoteStatus, setAllMounted, switchService } from "./remote_mount.ts";
import { showAddRemote, showRemoteConfig, startRemoteTutorial } from "./remote_settings.ts";
import { applyRemoteAttention, browserSignInStarted, remotesAuthenticated, signInFromMenu } from "./remote_sign_in.ts";
import { remoteById, remoteState } from "./remote_state.ts";
import { queueUsageRefresh } from "./remote_usage.ts";
import { preferences } from "./settings_state.ts";
import { tutorialIsActive } from "./tutorial.ts";
import { scheduleNativeLayout } from "./window_size.ts";

export async function listenForFocus(): Promise<void> {
  await listenRestoreKeyboardFocus(toRemotes => {
    if (tutorialIsActive() && !document.querySelector(".modal-layer")) startRemoteTutorial();
    windowGotFocus(toRemotes);
  });
}

/** Events for both windows. */
export async function listenForRemotesAndFiles(): Promise<void> {
  await listenBrowserAuthStarted(browserSignInStarted);
  await listenRemoteAuthenticated(ids => {
    const refresh = ids.includes(browserState.remoteId) && remoteState.needSignIn.has(browserState.remoteId);
    remotesAuthenticated(ids);
    if (refresh) void refreshFolder();
  });
  await listenRemoteAttention(applyRemoteAttention);
  await listenFolderUpdated(async (remoteId, path) => {
    const snapshot = await listFolder(remoteId, path, true);
    rememberFolder(snapshot);
    if (!isShown(remoteId, path)) return;
    browserState.snapshot = snapshot;
    browserState.loading = false;
    applyBrowserFolderView({ keepFocus: fileListHasFocus(), reveal: false });
    scheduleNativeLayout(0);
  });
  await listenNativeFileDrop(drop => void uploadDroppedFiles(drop));
}

const trayCommands: Record<string, () => unknown> = {
  "refresh": refreshRemoteStatus,
  "mount-all": () => setAllMounted(true),
  "unmount-all": () => setAllMounted(false),
  "add-remote": () => showAddRemote(),
  "settings": () => showAppSettings(),
  "license": openLicense,
  "about": showAbout,
  "report-bug": () => reportBug(),
  "shortcuts": showShortcuts,
  "export-config": exportBundle,
  "import-config": () => importBundle(refreshRemoteStatus),
  "sync-all": synchronizeAllOffline,
  "remove-all-offline": () => removeOfflineFiles(),
  "clear-all-cache": () => clearCache(),
  "open-config-backup": openConfigBackupFolder,
};

const trayRemoteCommands: Record<string, (remote: Remote) => unknown> = {
  "select": remote => selectRemote(remote.id),
  "mount": remote => changeRemoteMount(remote.id),
  "folder": remote => openMountedFolder(remote.id, ""),
  "web": remote => openRemoteWeb(remote.id),
  "config": showRemoteConfig,
  "reauth": remote => signInFromMenu(remote.id),
  "sync": remote => synchronizeOffline(remote.id),
  "remove-offline": remote => removeOfflineFiles(remote.id),
  async "clear-cache"(remote) {
    await clearResolvedCache(remote.id);
    if (browserState.remoteId === remote.id) await refreshFolder();
  },
};

/** A command for one remote is `remote-action:<action>:<remote ID>`. An ID can have colons. */
function runTrayCommand(command: string): void {
  const [, action, id] = /^remote-action:([^:]*):(.*)$/s.exec(command) ?? [];
  const remote = remoteById(id);
  if (remote) void trayRemoteCommands[action]?.(remote);
  else void trayCommands[command]?.();
}

export async function listenForTray(): Promise<void> {
  await listenTrayAnchor(() => scheduleNativeLayout(0));
  await listenTrayCommand(runTrayCommand);
}

export const listenForUsage = () => listenRemoteUsageDirty(queueUsageRefresh);

/** The browser window asks the main window to change the service of a card. */
export async function listenForService(): Promise<void> {
  await listenGoogleService(id => {
    const service = remoteState.all.find(remote => remote.id === id && remote.googleGroup);
    if (service) void switchService(service);
  });
}

/** Lets the browser window follow the main window. */
export async function listenForMainWindow(): Promise<void> {
  await listenBrowserState(followMainWindow);
  await listenUiPreferences(changed => {
    Object.assign(preferences, changed);
    applyPreferences();
    render();
  });
}

async function followMainWindow(state: SharedBrowserState): Promise<void> {
  const generation = ++browserState.selectionGeneration;
  const isNewest = () => generation === browserState.selectionGeneration;
  const keepFocus = Boolean(state.focus);
  const remotes = await listRemotes();
  if (!isNewest()) return;
  remoteState.all = remotes;
  await syncBrowserMemory();
  if (!isNewest()) return;
  ++browserState.requestGeneration;
  remoteState.active = state.remoteId;
  showFolder(state.remoteId, state.path || rememberedFolderPath(state.remoteId));
  applyBrowserFolderView({ reveal: true, keepFocus });
  searchShownRemote();
  scheduleNativeLayout(0);
  await loadSnapshot();
  if (!isNewest()) return;
  applyBrowserFolderView({ reveal: true, keepFocus });
  if (keepFocus) fileList?.focus();
  scheduleNativeLayout(0);
}
