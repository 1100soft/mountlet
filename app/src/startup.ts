// Starting the app, step by step. The order matters: the window appears first, because
// the license, rclone and the network can each take many seconds.

import { applyPreferences } from "./appearance.ts";
import {
    autoMountRemoteIds, desktopHints, emitBrowserState, getBrowserState, listenNativeLayout, loadAppSettings, loadBrowserMemory, loadPreferences,
    loadShortcuts, quitApp, reconcileGoogleRemotes, remoteRegistrationOrder, setDetachedBrowser, showStartupWindows, startInitialMetadataIndex,
} from "./backend.ts";
import { rememberedFolderPath, setBrowserMemory } from "./browser_memory.ts";
import { loadSnapshot, scheduleFolderPoll, searchShownRemote } from "./browser_navigation.ts";
import { renderBrowserOnly } from "./browser_pane.ts";
import { browserState } from "./browser_state.ts";
import { showError } from "./dialogs.ts";
import { showToast } from "./dom.ts";
import { restoreFocusOwner } from "./focus.ts";
import { askAboutCrash } from "./help_dialogs.ts";
import { applyStartupLicense, openLicense, renewStoredLicense, requestStartupLicense } from "./license_gate.ts";
import { licenseLocked } from "./license_state.ts";
import { listenForFocus, listenForMainWindow, listenForRemotesAndFiles, listenForService, listenForTray, listenForUsage } from "./native_events.ts";
import { scheduleNoticeCheck } from "./notices.ts";
import { scheduleOfflineScan } from "./offline_files.ts";
import { render } from "./page.ts";
import { ensurePrerequisites } from "./prerequisites.ts";
import { changeRemoteMount } from "./remote_mount.ts";
import { startRemoteTutorial } from "./remote_settings.ts";
import { chosenService, reloadRemotes, remoteState } from "./remote_state.ts";
import { queueUsageRefresh } from "./remote_usage.ts";
import { isBrowserWindow, preferences, settingsState } from "./settings_state.ts";
import { resolveShortcutSettings } from "./shortcuts.ts";
import { tutorialWasSeen } from "./tutorial.ts";
import { layoutNativeWindows, nativeLayoutChanged } from "./window_size.ts";

export async function start(): Promise<void> {
  await listenForFocus();
  if (!isBrowserWindow) await showStartupWindows();
  await loadSettingsAndLicense();
  await listenNativeLayout(nativeLayoutChanged);
  if (!isBrowserWindow && !await prepareDesktop()) { await quitApp(); return; }
  await listenForRemotesAndFiles();
  if (isBrowserWindow) await startBrowserWindow();
  else await startMainWindow();
}

async function loadSettingsAndLicense(): Promise<void> {
  const license = requestStartupLicense();
  const [saved, settings, memory, shortcuts, registrationOrder] = await Promise.all([
    loadPreferences(), loadAppSettings(), loadBrowserMemory(), loadShortcuts(), remoteRegistrationOrder(),
  ]);
  const status = await license;
  remoteState.registrationOrder = registrationOrder;
  settingsState.saved = settings;
  settingsState.shortcuts = resolveShortcutSettings(shortcuts);
  setBrowserMemory(memory);
  if (saved) Object.assign(preferences, saved);
  applyPreferences();
  await applyStartupLicense(status);
}

/** Returns false if the app cannot work here. */
async function prepareDesktop(): Promise<boolean> {
  settingsState.hints = await desktopHints();
  if (settingsState.hints.wayland) {
    // Wayland does not let an app place one window beside another.
    preferences.mode = "single";
    if (settingsState.saved) settingsState.saved.windowMode = "single";
  }
  return ensurePrerequisites();
}

async function loadRemotes(): Promise<void> {
  await reloadRemotes();
  const first = remoteState.all[0];
  remoteState.active = browserState.remoteId = first ? chosenService(first).id : "";
  browserState.path = rememberedFolderPath(browserState.remoteId);
}

async function startBrowserWindow(): Promise<void> {
  await loadRemotes();
  const shown = await getBrowserState();
  if (shown) {
    remoteState.active = browserState.remoteId = shown.remoteId;
    browserState.path = shown.path;
  }
  await listenForMainWindow();
  render();
  await startRemoteBrowsing();
}

async function startMainWindow(): Promise<void> {
  await listenForUsage();
  await listenForTray();
  await reconcileGoogleRemotes().catch(error => showError("Google setup", error));
  await loadRemotes();
  await listenForService();
  render();
  if (!tutorialWasSeen()) queueMicrotask(startRemoteTutorial);
  window.setInterval(() => void renewStoredLicense(), 60_000);
  if (licenseLocked()) {
    void setDetachedBrowser(false);
    void openLicense();
    void layoutNativeWindows().then(() => showStartupWindows());
    return;
  }
  if (preferences.mode === "multiple") {
    await setDetachedBrowser(true);
    await emitBrowserState(browserState.remoteId, browserState.path);
  }
  await startRemoteBrowsing();
}

let browsing = false;

/** Shows the first folder and starts the work in the background. Needs a license, so it can come later. */
export async function startRemoteBrowsing(): Promise<void> {
  if (browsing) return;
  browsing = true;
  const browserIsHere = isBrowserWindow || preferences.mode === "single";
  if (browserState.remoteId) {
    await loadSnapshot();
    if (browserIsHere) renderBrowserOnly();
    else await emitBrowserState(browserState.remoteId, browserState.path);
  }
  scheduleFolderPoll();
  if (!isBrowserWindow) {
    for (const remote of remoteState.all) queueUsageRefresh(remote.id);
    window.setTimeout(() => void startInitialMetadataIndex(), 4000);
    await layoutNativeWindows();
    await showStartupWindows();
  }
  if (browserIsHere) searchShownRemote();
  if (!isBrowserWindow) {
    window.setTimeout(() => void autoMount(), Math.max(0, (settingsState.saved?.autoMountDelay ?? 2) * 1000));
    scheduleNoticeCheck(2500);
    scheduleOfflineScan();
    window.setTimeout(() => void askAboutCrash(), 1200);
  }
  // The window can have got the focus before there was a card to give it to.
  queueMicrotask(restoreFocusOwner);
}

async function autoMount(): Promise<void> {
  try {
    for (const remoteId of await autoMountRemoteIds()) await changeRemoteMount(remoteId);
  } catch (error) {
    console.error("Auto-mount failed", error);
    showToast("Auto-mount could not start. Try Mount all or check the remote list.");
  }
}
