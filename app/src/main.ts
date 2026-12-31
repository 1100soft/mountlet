import { openAddRemoteDialog } from "./add_remote_dialog.ts";
import { applyWindowLayout, appVersion, autoMountRemoteIds, bugReportPreview, checkPrerequisites, clearResolvedCache, completeStartupSmoke, configWizardStep, deleteRemote, desktopHints, emitBrowserState, emitRemoteAttention, emitRemoteAuthenticated, emitUiPreferences, ensureGooglePair, focusNativeWindow, getBrowserState, invalidateFolder, licenseStatus, listenBrowserAuthStarted, listenBrowserState, listenFolderUpdated, listenGoogleService, listenNativeFileDrop, listenNativeLayout, listenRemoteAttention, listenRemoteAuthenticated, listenRemoteUsageDirty, listenRestoreKeyboardFocus, listenTrayAnchor, listenTrayCommand, listenUiPreferences, listFileManagers, listFolder, listRemotes, loadAppSettings, loadBrowserMemory, loadPreferences, loadRemoteConfig, loadShortcuts, oauthClientAvailability, openConfigBackupFolder, openConfigFile, openExternal, openMountedFolder, openRemoteWeb, quitApp, reauthenticateRemote, reconcileGoogleRemotes, refreshLicense, refreshNativeTrayMenu, refreshRemoteUsage, rememberBrowserState, remoteRegistrationOrder, reorderRemotes, requestGoogleService, saveAppSettings, saveRemoteConfig, searchIndex, setDetachedBrowser, setWindowPinned, showStartupWindows, startInitialMetadataIndex, startupSmokeEnabled, toggleRemoteMount, uploadLocalPaths, type LicenseStatus, type RemoteAttention, type SearchEntry } from "./backend.ts";
import { persistBrowserFolder, persistBrowserPath, rememberedFolderPath, setBrowserMemory, syncBrowserMemory } from "./browser_memory.ts";
import { currentSelection, loadSnapshot, refreshFolder, scheduleFolderPoll, selectRemote, stopFolderPoll } from "./browser_navigation.ts";
import { applyBrowserFolderView, fileList, renderBrowserOnly, renderBrowserPane } from "./browser_pane.ts";
import { browserState, isShown, rememberFolder, showFolder, showNoRemote } from "./browser_state.ts";
import { currentConfigSyncStatus, exportBundle, importBundle, pullConfiguration, pushConfiguration } from "./config_bundle.ts";
import { showContextMenu, type ContextAction } from "./context_menu.ts";
import { confirmOwned, promptWizardOption, showError, trapModalFocus } from "./dialogs.ts";
import { bounded, element, showToast } from "./dom.ts";
import { applyMetricVariables, metricsAt, scaledMetric } from "./geometry.ts";
import { openGoogleAccountDialog } from "./google_account_dialog.ts";
import { googleCards, isGoogle, sameRemoteCard } from "./google_remotes.ts";
import { askAboutCrash, reportBug, showAbout } from "./help_dialogs.ts";
import { actionIcon, chromeIcon, providerIcon, refreshTintedIcons } from "./icons.ts";
import { showLicense } from "./license_dialog.ts";
import { resolveStartupLicense } from "./license_startup.ts";
import { licenseLocked, licenseState, setLicense } from "./license_state.ts";
import { formatBytes, MAX_ZOOM_STEP, MIN_ZOOM_STEP, zoomFactor, type Preferences, type Remote } from "./model.ts";
import { refreshNoticeIndicator, scheduleNoticeCheck, showNotices } from "./notices.ts";
import { clearCache, removeOfflineFiles, scheduleOfflineScan, synchronizeAllOffline, synchronizeOffline } from "./offline_files.ts";
import { authenticationFieldChanged, defaultOAuthClient, describeRemoteFailure, OAUTH_REMOTE_TYPES, SIGN_IN_REQUIRED } from "./remote_auth.ts";
import { checkRemoteSettingsForm } from "./remote_dialog_smoke.ts";
import { armRemoteHover, hoverSelects, suppressRemoteHover } from "./remote_hover.ts";
import { clearRemoteProblems, isOnCard, remoteById, remoteState, updateRemote } from "./remote_state.ts";
import { finishSearch, searchHasResults, searchIsActive, searchState, type SearchScope } from "./search_state.ts";
import { openAppSettingsDialog } from "./settings_dialog.ts";
import { isBrowserWindow, isShortcut, preferences, settingsState } from "./settings_state.ts";
import { resolveShortcutSettings } from "./shortcuts.ts";
import { openShortcutDialog } from "./shortcuts_dialog.ts";
import "./style.css";
import { finishTutorial, hideTutorial, startTutorial, tutorialIsActive, tutorialWasSeen } from "./tutorial.ts";

let browserAuthWaiting = 0;
let nativeLayoutTimer = 0;
let modalMinHeight = 0;
let focusRefreshTimer = 0;
let zoomRenderTimer = 0;
let persistUiTimer = 0;
let cachedBrowserSide: "left" | "right" = "right";
let nativeBrowserInnerHeight = 0;
let lastFocusOwner: "main" | "browser" | "global-search" | "remote-search" = "main";
let parkedFocusOwner: "main" | "browser" | "global-search" | "remote-search" | null = null;
let globalPreviewGeneration = 0;
const pendingReauthentication = new Set<string>();
const usageRefreshQueue = new Set<string>();
let usageRefreshTimer = 0;
let usageRefreshActive = 0;
let draggedRemote = "";
let windowPinned = false;

const app = document.querySelector<HTMLDivElement>("#app")!;

let startupLicenseRequest: Promise<LicenseStatus | null> | null = null;

function applyLicense(status: LicenseStatus | null): void {
  setLicense(status);
  render();
  scheduleNativeLayout(0);
}

let licenseRenewalPending = false;
let browsingStarted = false;

async function resumeLicensedUi(): Promise<void> {
  if (!isBrowserWindow && preferences.mode === "multiple") {
    await setDetachedBrowser(true);
    if (browserState.remoteId) await emitBrowserState(browserState.remoteId, browserState.path);
  }
  await startRemoteBrowsing();
  scheduleFolderPoll();
}

async function renewStoredLicense(): Promise<void> {
  if (isBrowserWindow || licenseRenewalPending) return;
  licenseRenewalPending = true;
  try {
    const local = await licenseStatus();
    if (local.state !== "expired" || !local.licenseKey || local.licenseKey !== licenseState.current?.licenseKey) return;
    const key = local.licenseKey;
    applyLicense(local);
    stopFolderPoll();
    const keyInput = document.querySelector<HTMLInputElement>(".license-key-controls input");
    const revision = licenseState.revision;
    const renewed = await refreshLicense();
    // A user may have activated a different key or deactivated while HTTP was
    // pending. Do not replace that newer dialog/application state.
    if (licenseState.revision !== revision || licenseState.current?.licenseKey !== key || licenseState.current.state === "licensed") return;
    applyLicense(renewed);
    if (renewed.state === "licensed") await resumeLicensedUi();
    if (document.querySelector(".license-dialog") && (!keyInput || keyInput.value.trim() === key)) void openLicense();
  } catch {
    // Remain locked, retaining the key so offline/server failures are retryable.
    const keyInput = document.querySelector<HTMLInputElement>(".license-key-controls input");
    if (keyInput && keyInput.value.trim() === licenseState.current?.licenseKey && !document.activeElement?.closest(".license-form")) void openLicense();
  } finally { licenseRenewalPending = false; }
}

async function openLicense(): Promise<void> {
  if (licenseState.checking && startupLicenseRequest) await startupLicenseRequest;
  await showLicense({
    apply: applyLicense,
    async activated() {
      await resumeLicensedUi();
      scheduleNativeLayout(0);
    },
    async deactivated(status) {
      setLicense(status);
      await setDetachedBrowser(false);
      render();
      scheduleNativeLayout(0);
    },
  });
}

export function fileListHasFocus(): boolean {
  return Boolean(document.activeElement?.closest("#browser-pane .file-viewport"));
}

function paneFocusOwner(): "main" | "browser" {
  if (isBrowserWindow || lastFocusOwner === "browser" || lastFocusOwner === "remote-search") return "browser";
  return "main";
}

export function syncFocusChrome(): void {
  const owner = document.hasFocus() ? paneFocusOwner() : "none";
  document.documentElement.dataset.focusOwner = owner;
  document.querySelector(".remote-pane")?.classList.toggle("focus-active", owner === "main");
  document.querySelector(".browser-pane")?.classList.toggle("focus-active", owner === "browser");
}

function rememberFocusOwner(target: EventTarget | null = document.activeElement): void {
  const active = target instanceof HTMLElement ? target : null;
  if (active?.closest(".browser-pane .search-input")) lastFocusOwner = "remote-search";
  else if (active?.closest(".remote-pane .search-input")) lastFocusOwner = "global-search";
  else if (active?.closest("#browser-pane")) lastFocusOwner = "browser";
  else lastFocusOwner = "main";
  syncFocusChrome();
}

export function focusSearchField(scope: "global" | "remote"): boolean {
  const field = document.querySelector<HTMLInputElement>(scope === "remote" ? ".browser-pane .search-input" : ".remote-pane .search-input");
  if (!field) return false;
  if (document.activeElement === field) return false;
  field.focus();
  field.select();
  rememberFocusOwner(field);
  return true;
}

function directionPointsToBrowser(key: string): boolean {
  return cachedBrowserSide === "left" ? key === "ArrowLeft" : key === "ArrowRight";
}

export function directionPointsToMain(key: string): boolean {
  return cachedBrowserSide === "left" ? key === "ArrowRight" : key === "ArrowLeft";
}

export function fileViewportBudget(): number {
  const metrics = metricsAt(preferences.zoomStep);
  const search = searchIsActive("remote") ? metrics.searchHeader + 6 * metrics.searchRow + scaledMetric(5, preferences.zoomStep) : 0;
  const fromNative = nativeBrowserInnerHeight > 0 ? nativeBrowserInnerHeight - metrics.browserChrome - search : 0;
  return Math.max(window.innerHeight - metrics.browserChrome - search, fromNative, 0);
}

function applyPreferences(): void {
  document.documentElement.dataset.theme = preferences.theme;
  document.documentElement.style.colorScheme = preferences.theme === "system" ? "light dark" : preferences.theme;
  document.documentElement.style.setProperty("--zoom", String(zoomFactor(preferences.zoomStep)));
  applyMetricVariables(preferences.zoomStep);
  refreshTintedIcons();
  localStorage.setItem("mountlet-mode", preferences.mode);
  localStorage.setItem("mountlet-theme", preferences.theme);
  localStorage.setItem("mountlet-zoom", String(preferences.zoomStep));
}

function persistLiveUi(): void {
  if (isBrowserWindow) return;
  window.clearTimeout(persistUiTimer);
  persistUiTimer = window.setTimeout(() => {
    if (document.querySelector(".modal-layer")) {
      persistLiveUi();
      return;
    }
    void (async () => {
      try {
        const current = settingsState.saved ?? await loadAppSettings();
        settingsState.saved = await saveAppSettings({
          ...current,
          windowMode: preferences.mode,
          theme: preferences.theme,
          zoomSteps: preferences.zoomStep,
          integratedFileEdits: preferences.integratedFileEdits,
          fileListMaxItems: preferences.fileListMaxItems,
        });
      } catch { /* config.toml is rewritten on the next zoom, theme, or settings save. */ }
    })();
  }, 200);
}

function cycleTheme(): void {
  preferences.theme = preferences.theme === "system" ? "light" : preferences.theme === "light" ? "dark" : "system";
  applyPreferences();
  render();
  persistLiveUi();
  if (!isBrowserWindow) void emitUiPreferences(preferences);
}

function availableDesktop() {
  const desktop = window.screen as Screen & { availLeft?: number; availTop?: number };
  return {
    availableX: desktop.availLeft ?? 0,
    availableY: desktop.availTop ?? 0,
    availableWidth: desktop.availWidth,
    availableHeight: desktop.availHeight,
  };
}

async function layoutNativeWindows(): Promise<void> {
  const metrics = metricsAt(preferences.zoomStep);
  const purchaseHeight = licenseState.current && licenseState.current.state !== "licensed" ? metrics.purchaseRow : 0;
  const globalSearchHeight = searchIsActive("global") ? metrics.searchHeader + 6 * metrics.searchRow + scaledMetric(4, preferences.zoomStep) : 0;
  const browserSearchHeight = searchIsActive("remote") ? metrics.searchHeader + 6 * metrics.searchRow + scaledMetric(5, preferences.zoomStep) : 0;
  const remotePane = document.querySelector<HTMLElement>(".remote-pane");
  const remoteList = document.querySelector<HTMLElement>(".remote-list");
  let layoutGlobalSearchHeight = globalSearchHeight;
  let remoteChromeHeight = metrics.remoteChrome + purchaseHeight + globalSearchHeight;
  let remoteCardTop = metrics.remoteCardTop + purchaseHeight + globalSearchHeight;
  if (remotePane && remoteList) {
    const paneRect = remotePane.getBoundingClientRect();
    const listRect = remoteList.getBoundingClientRect();
    const listStyle = getComputedStyle(remoteList);
    const borderTop = Number.parseFloat(listStyle.borderTopWidth) || 0;
    const borderBottom = Number.parseFloat(listStyle.borderBottomWidth) || 0;
    // Derive fixed chrome from the actual rendered boxes. CSS gaps can be
    // fractional at non-default zoom and must not be reconstructed by adding
    // independently rounded reference metrics.
    remoteCardTop = Math.ceil(listRect.top - paneRect.top + borderTop);
    remoteChromeHeight = Math.ceil(
      (listRect.top - paneRect.top + borderTop)
      + (paneRect.bottom - listRect.bottom + borderBottom),
    );
    // The measured chrome already includes the visible global-results box.
    layoutGlobalSearchHeight = 0;
  }
  await applyWindowLayout({
    mode: licenseLocked() ? "single" : preferences.mode,
    // The detached browser follows the displayed remote, including previews.
    selectedIndex: Math.max(0, visibleRemotes().findIndex(remote => isOnCard(remote, browserState.remoteId))),
    remoteCount: visibleRemotes().length,
    browserItems: preferences.fileListMaxItems > 0
      ? Math.min(browserState.snapshot?.entries.length ?? 0, preferences.fileListMaxItems)
      : browserState.snapshot?.entries.length ?? 0,
    remoteCardTop,
    globalSearchHeight: layoutGlobalSearchHeight,
    browserSearchHeight,
    remoteChromeHeight,
    remoteRowHeight: metrics.remoteRow,
    remoteListMinHeight: scaledMetric(180, preferences.zoomStep),
    remotePaneWidth: metrics.remotePaneWidth,
    singleWindowWidth: metrics.singleWindowWidth,
    browserChromeHeight: metrics.browserChrome,
    browserRowHeight: metrics.fileRow,
    browserWidth: metrics.browserWidth,
    browserMinHeight: preferences.mode === "single" ? scaledMetric(340, preferences.zoomStep) : metrics.browserMinHeight,
    dialogMinHeight: modalMinHeight,
    ...availableDesktop(),
  });
}

export function scheduleNativeLayout(delay = 70): void {
  window.clearTimeout(nativeLayoutTimer);
  nativeLayoutTimer = window.setTimeout(() => void layoutNativeWindows(), delay);
}

document.addEventListener("mountlet-modal-change", () => {
  if (isBrowserWindow) return;
  requestAnimationFrame(() => {
    const dialog = document.querySelector<HTMLElement>(".modal-layer .modal-dialog");
    const layer = dialog?.closest<HTMLElement>(".modal-layer");
    const nextHeight = dialog && layer
      ? Math.ceil(dialog.scrollHeight + 2 * (Number.parseFloat(getComputedStyle(layer).paddingTop) || 0))
      : 0;
    if (nextHeight === modalMinHeight) return;
    modalMinHeight = nextHeight;
    scheduleNativeLayout(0);
  });
});

function setZoom(delta: number): void {
  preferences.zoomStep = Math.min(MAX_ZOOM_STEP, Math.max(MIN_ZOOM_STEP, preferences.zoomStep + delta));
  renderFooter();
  window.clearTimeout(zoomRenderTimer);
  zoomRenderTimer = window.setTimeout(() => {
    applyPreferences(); document.dispatchEvent(new Event("mountlet-resize")); scheduleNativeLayout(0);
    persistLiveUi();
    if (!isBrowserWindow) void emitUiPreferences(preferences);
  }, 80);
}

function resetZoom(): void {
  preferences.zoomStep = 0; renderFooter(); window.clearTimeout(zoomRenderTimer);
  zoomRenderTimer = window.setTimeout(() => {
    applyPreferences(); document.dispatchEvent(new Event("mountlet-resize")); scheduleNativeLayout(0);
    persistLiveUi();
    if (!isBrowserWindow) void emitUiPreferences(preferences);
  }, 80);
}

function renderToolbar(): HTMLElement {
  const header = element("header", "app-header");
  const menu = element("nav", "menu-bar");
  ["App", "Mount", "Config", "Help"].forEach(label => {
    const button = element("button", "menu-button", label);
    button.type = "button";
    button.addEventListener("click", event => showApplicationMenu(label, event));
    menu.append(button);
  });
  header.append(menu);

  const toolbar = element("div", "toolbar");
  const settingsButton = actionIcon("⚙", "App configuration");
  settingsButton.addEventListener("click", () => void showAppSettings());
  const pushConfig = actionIcon("⇧", "Push configuration");
  pushConfig.addEventListener("click", () => void pushConfiguration());
  const pullConfig = actionIcon("⇩", "Pull configuration");
  pullConfig.addEventListener("click", () => void pullConfiguration(refreshRemoteStatus));
  if (settingsState.saved?.configSyncRemote) void currentConfigSyncStatus().then(status => {
    if (!pushConfig.isConnected || !pullConfig.isConnected) return;
    pushConfig.classList.toggle("sync-dirty", status.localChanged);
    pushConfig.title = status.localChanged ? "Push configuration (local config changed)" : "Push configuration";
    pullConfig.classList.toggle("sync-dirty", status.remoteChanged);
    pullConfig.title = status.remoteChanged ? "Pull configuration (synced config changed)" : "Pull configuration";
  });
  const syncAll = actionIcon("↻", "Sync all cached files");
  syncAll.addEventListener("click", () => void synchronizeAllOffline());
  const removeOffline = actionIcon("⇊", "Remove all offline copies");
  removeOffline.addEventListener("click", () => void removeOfflineFiles());
  const clearAll = actionIcon("⌫", "Clear all cached files");
  clearAll.addEventListener("click", () => void clearCache());
  toolbar.append(
    settingsButton,
    pushConfig,
    pullConfig,
    syncAll,
    removeOffline,
    clearAll,
  );
  const sort = actionIcon("⇅", "Sort remotes");
  sort.addEventListener("click", event => {
    event.stopPropagation();
    document.querySelector(".sort-popup")?.remove();
    const popup = element("div", "sort-popup");
    [["registration", "Registration time"], ["name", "Name"], ["provider", "Provider"], ["size", "Total size, largest first"], ["used", "Used space, largest first"], ["remaining", "Remaining space, lowest first"]].forEach(([value, label]) => {
      const option = element("button", "", label);
      option.type = "button";
      option.addEventListener("click", () => {
        if (["size", "used", "remaining"].includes(value) && remoteState.all.some(remote => remote.usedBytes == null || remote.totalBytes == null)) {
          showToast("Storage usage is loading. Try again when the values appear.");
          popup.remove();
          return;
        }
        const sorted = [...remoteState.all];
        if (value === "registration") {
          const ranks = new Map(remoteState.registrationOrder.map((id, index) => [id, index]));
          sorted.sort((left, right) => (ranks.get(left.id) ?? Number.MAX_SAFE_INTEGER) - (ranks.get(right.id) ?? Number.MAX_SAFE_INTEGER));
        } else if (value === "name") sorted.sort((left, right) => left.name.localeCompare(right.name));
        else if (value === "provider") sorted.sort((left, right) => left.providerLabel.localeCompare(right.providerLabel) || left.name.localeCompare(right.name));
        else if (value === "size") sorted.sort((left, right) => (right.totalBytes ?? 0) - (left.totalBytes ?? 0));
        else if (value === "used") sorted.sort((left, right) => (right.usedBytes ?? 0) - (left.usedBytes ?? 0));
        else if (value === "remaining") sorted.sort((left, right) => ((left.totalBytes ?? 0) - (left.usedBytes ?? 0)) - ((right.totalBytes ?? 0) - (right.usedBytes ?? 0)));
        remoteState.all = sorted;
        remoteState.sortMode = "manual";
        remoteState.sortReverse = false;
        persistRemoteOrder();
        popup.remove();
        renderRemoteList();
      });
      popup.append(option);
    });
    const reverse = element("button", "", "Reverse order");
    reverse.type = "button";
    reverse.addEventListener("click", () => {
      remoteState.all = [...remoteState.all].reverse();
      remoteState.sortMode = "manual";
      remoteState.sortReverse = false;
      persistRemoteOrder();
      popup.remove();
      renderRemoteList();
    });
    popup.append(reverse);
    header.append(popup);
  });
  const notifications = actionIcon("♧", "Notifications");
  notifications.classList.add("notification-button");
  notifications.addEventListener("click", () => void showNotices());
  const pin = actionIcon("⌖", "Keep window visible");
  pin.classList.toggle("active", windowPinned);
  if (settingsState.hints && !settingsState.hints.pinSupported) {
    pin.disabled = true;
    pin.title = "GNOME on Wayland does not allow apps to pin their own windows.";
  } else {
    pin.addEventListener("click", () => { windowPinned = !windowPinned; pin.classList.toggle("active", windowPinned); void setWindowPinned(windowPinned); });
  }
  toolbar.append(sort, notifications, pin);
  header.append(toolbar);
  queueMicrotask(() => void refreshNoticeIndicator());
  return header;
}

function showApplicationMenu(label: string, event: MouseEvent): void {
  const separators = { separator: true } as ContextAction;
  if (label === "App") showContextMenu(event, [
    { label: "Update status", run: () => void refreshRemoteStatus() }, separators,
    { label: "Sync cached files now", run: () => void synchronizeAllOffline() },
    { label: "Remove all offline files", run: () => void removeOfflineFiles() },
    { label: "Clear all resolved cache", run: () => void clearCache() }, separators,
    { label: "License", run: () => void openLicense() }, separators,
    { label: "Quit", run: () => void quitApp() },
  ]);
  else if (label === "Mount") showContextMenu(event, [
    { label: "Mount all", enabled: remoteState.all.length > 0, run: () => void setAllMounted(true) },
    { label: "Unmount all", enabled: remoteState.all.length > 0, run: () => void setAllMounted(false) }, separators,
    { label: "Add remote", run: () => void showAddRemote() },
  ]);
  else if (label === "Config") showContextMenu(event, [
    { label: "Export config bundle", run: () => void exportBundle() }, { label: "Import config bundle", run: () => void importBundle(refreshRemoteStatus) },
    { label: "Open config backup folder", run: () => void openConfigBackupFolder() }, separators,
    { label: "Set config sync location", run: () => void showAppSettings("Config Sync") }, { label: "Push config to sync location", run: () => void pushConfiguration() },
    { label: "Pull config from sync location", run: () => void pullConfiguration(refreshRemoteStatus) }, separators,
    { label: "Open rclone config file", run: () => void openConfigFile("rclone") },
    { label: "Open App config file", run: () => void openConfigFile("app") },
    { label: "Open Mounts config file", run: () => void openConfigFile("mounts") },
  ]);
  else showContextMenu(event, [
    { label: "Add a remote tutorial", run: () => startRemoteTutorial() },
    { label: "Keyboard shortcuts", run: () => void showShortcuts() },
    { separator: true },
    { label: "Report bug", run: () => reportBug() },
    { label: "About Mountlet", run: () => void showAbout() },
  ]);
}

async function showShortcuts(): Promise<void> {
  const settings = await loadAppSettings();
  openShortcutDialog(settings, async next => {
    settingsState.saved = await saveAppSettings(next);
    settingsState.shortcuts = resolveShortcutSettings(settingsState.saved.shortcuts);
  });
}

async function refreshRemoteStatus(): Promise<void> {
  remoteState.all = await listRemotes();
  renderRemoteList();
  if (!isBrowserWindow) void refreshNativeTrayMenu();
}

async function setAllMounted(mounted: boolean): Promise<void> {
  // Tray menus and another Mountlet window can leave this renderer's status
  // snapshot stale. Refresh actual mount points before issuing toggle commands.
  await refreshRemoteStatus();
  const pending: string[] = [];
  for (const remote of [...remoteState.all]) {
    if (remote.mounted !== mounted && await changeRemoteMount(remote.id)) pending.push(remote.name);
  }
  if (pending.length === 1) showToast(`${pending[0]} needs to be signed in.`);
  else if (pending.length > 1) showToast(`${pending.length} remotes need to be signed in.`);
}

function applyRemoteAttention(attention: RemoteAttention): void {
  const failure = describeRemoteFailure(attention.failure);
  if (failure.silent) return;
  remoteState.errors.set(attention.remoteId, failure.message);
  if (failure.signIn || attention.signInAttempt) remoteState.needSignIn.add(attention.remoteId);
  if (attention.signInAttempt) remoteState.signInFailures.set(attention.remoteId, failure.message);
  if (attention.remoteId === browserState.remoteId) {
    browserState.error = failure.message;
    if (isBrowserWindow || preferences.mode === "single") applyBrowserFolderView({ keepFocus: fileListHasFocus(), reveal: false });
  }
  renderRemoteList();
}

function showBrowserAuthNotice(): void {
  if (document.querySelector(".browser-auth-notice")) return;
  const notice = element("div", "browser-auth-notice", "A browser window was opened to sign in. Finish there, then return here.");
  notice.setAttribute("role", "status");
  document.body.append(notice);
}

function hideBrowserAuthNotice(): void {
  document.querySelector(".browser-auth-notice")?.remove();
}

function queueUsageRefresh(remoteId: string): void {
  usageRefreshQueue.add(remoteId);
  if (usageRefreshTimer) return;
  usageRefreshTimer = window.setTimeout(async function drain() {
    usageRefreshTimer = 0;
    if (remoteState.pendingMounts.size) { usageRefreshTimer = window.setTimeout(drain, 250); return; }
    while (usageRefreshActive < 2) {
      const next = usageRefreshQueue.values().next().value as string | undefined;
      if (!next) break;
      usageRefreshQueue.delete(next);
      usageRefreshActive += 1;
      void refreshRemoteUsage(next).then(updated => {
        updateRemote(next, updated);
        renderRemoteList();
      }).catch(() => undefined).finally(() => {
        usageRefreshActive -= 1;
        if (usageRefreshQueue.size) queueUsageRefresh(usageRefreshQueue.values().next().value as string);
      });
    }
  }, 150);
}

async function runRemoteConfigWizard(remoteId: string, localAuth?: boolean): Promise<boolean> {
  let state = "";
  let result = "";
  for (let count = 0; count < 64; count += 1) {
    browserAuthWaiting += 1;
    const step = await configWizardStep(remoteId, state, result, localAuth).finally(() => { browserAuthWaiting -= 1; hideBrowserAuthNotice(); });
    if (step.error) throw step.error;
    if (!step.state) return true;
    state = step.state;
    const option = step.option;
    const name = String(option.Name ?? "");
    const type = String(option.Type ?? "").toLocaleLowerCase();
    const help = String(option.Help ?? "").trim();
    const defaultValue = String(option.DefaultStr ?? option.Default ?? step.result ?? "");
    const searchText = `${name} ${help}`.toLocaleLowerCase();
    if (name === "config_is_local") result = localAuth === false ? "false" : "true";
    else if (name === "config_shared_client_id") result = "true";
    else if (["config_edit_advanced", "edit_advanced"].includes(name)) result = "false";
    else if (type === "bool" && (name.toLocaleLowerCase().includes("warning") || searchText.startsWith("warning") || searchText.includes(" important "))) result = "true";
    else {
      const examples = Array.isArray(option.Examples) ? option.Examples as Array<Record<string, unknown>> : [];
      const choices = type === "bool" ? [{ value: "true", label: "Yes" }, { value: "false", label: "No" }] : option.Exclusive
        ? examples.map(example => ({ value: String(example.Value ?? ""), label: String(example.Help ?? example.Value ?? "").trim().split("\n")[0] })) : [];
      const answer = await promptWizardOption(name.replace(/^config_/, "").replaceAll("_", " ") || "Remote configuration", help || "Enter the value requested by rclone.", defaultValue, Boolean(option.IsPassword), choices);
      if (answer === null) return false;
      result = answer;
    }
  }
  throw new Error("rclone returned too many configuration questions");
}

function persistRemoteOrder(): void {
  const order = remoteState.all.map(remote => remote.id);
  localStorage.setItem("mountlet-remote-order", JSON.stringify(order));
  void reorderRemotes(order);
}

async function showAppSettings(initialPage?: string): Promise<void> {
  settingsState.saved = await loadAppSettings();
  const managers = await listFileManagers().catch(() => []);
  openAppSettingsDialog({ ...settingsState.saved, zoomSteps: preferences.zoomStep }, remoteState.all, async next => {
    const previousMode = preferences.mode;
    settingsState.saved = await saveAppSettings(next);
    preferences.mode = settingsState.saved.windowMode;
    preferences.theme = settingsState.saved.theme;
    preferences.zoomStep = settingsState.saved.zoomSteps;
    preferences.integratedFileEdits = settingsState.saved.integratedFileEdits;
    preferences.fileListMaxItems = settingsState.saved.fileListMaxItems;
    settingsState.shortcuts = resolveShortcutSettings(settingsState.saved.shortcuts);
    applyPreferences();
    if (previousMode !== preferences.mode) await setDetachedBrowser(preferences.mode === "multiple");
    render();
    if (preferences.mode === "multiple" && browserState.remoteId) await emitBrowserState(browserState.remoteId, browserState.path);
    await emitUiPreferences(preferences);
    scheduleNativeLayout(0);
  }, { fileManagers: managers, wayland: Boolean(settingsState.hints?.wayland), initialPage });
}

function usage(remote: Remote): HTMLElement {
  const box = element("div", "usage");
  if (remote.usedBytes == null || remote.totalBytes == null) {
    const info = element("span", "usage-info", "ⓘ");
    info.title = "This provider does not expose storage usage information.";
    const line = element("span", "usage-line");
    line.append(info);
    box.append(line);
    return box;
  }
  const ratio = Math.min(1, remote.usedBytes / remote.totalBytes);
  const meter = element("div", "usage-meter");
  const fill = element("span", "usage-fill");
  fill.style.width = `${ratio * 100}%`;
  meter.append(fill);
  const line = element("span", "usage-line");
  line.append(element("span", "usage-text", `${formatBytes(remote.usedBytes)}/${formatBytes(remote.totalBytes)}`));
  box.append(meter, line);
  return box;
}

export function updateRemoteCardState(card: HTMLElement): void {
  const representative = remoteById(card.dataset.remoteId);
  const active = isOnCard(representative, remoteState.active);
  const previewing = !active && isOnCard(representative, remoteState.target);
  card.classList.toggle("selected", active);
  card.classList.toggle("previewing", previewing);
  card.setAttribute("aria-current", String(active));
  if (previewing) card.setAttribute("aria-description", "Previewing files without changing the active remote.");
  else card.removeAttribute("aria-description");
}

function remoteCard(representative: Remote): HTMLElement {
  const remote = googleCardService(representative);
  const card = element("button", "remote-card");
  card.type = "button";
  card.disabled = licenseLocked();
  card.dataset.remoteId = representative.id;
  updateRemoteCardState(card);
  card.draggable = remoteState.sortMode === "manual" && !remoteState.sortReverse;
  const state = element("img", `mount-state${remote.mounted ? " mounted" : ""}${remoteState.pendingMounts.has(remote.id) ? " working" : ""}${remoteState.errors.has(remote.id) ? " error" : ""}`) as HTMLImageElement;
  state.src = remote.mounted ? "/assets/status-mounted.svg" : "/assets/status-cloud.svg";
  state.alt = remoteState.pendingMounts.has(remote.id) ? "Working" : remoteState.errors.has(remote.id) ? "Error" : remote.mounted ? "Mounted" : "Cloud only";
  state.classList.add("row-control");
  state.title = remoteState.errors.get(remote.id) ?? (remoteState.pendingMounts.has(remote.id) ? `${remote.name} (${remote.providerLabel}) is working…` : remote.mounted
    ? `${remote.name} (${remote.providerLabel}) is mounted. Click to open in the system file manager.`
    : `${remote.name} (${remote.providerLabel}) is available in the cloud.`);
  if (remote.mounted) state.addEventListener("click", event => { event.stopPropagation(); void openMountedFolder(remote.id, ""); });
  const provider = providerIcon(remote.provider, remote.providerLabel);
  provider.classList.add("row-control");
  provider.addEventListener("mousedown", event => event.preventDefault());
  provider.title = `Open ${remote.providerLabel} in web`;
  provider.addEventListener("click", event => { event.stopPropagation(); void openRemoteWeb(remote.id); });
  const titleGroup = element("span", "remote-title-group");
  if (remote.googleGroup) {
    for (const service of googleServices(remote)) {
      const icon = providerIcon(service.provider, service.providerLabel);
      icon.classList.add("row-control"); icon.title = `Open ${service.providerLabel} in web`;
      icon.addEventListener("mousedown", event => event.preventDefault());
      icon.addEventListener("click", event => { event.stopPropagation(); void openRemoteWeb(service.id); });
      titleGroup.append(icon);
    }
  } else titleGroup.append(provider);
  titleGroup.append(element("span", "remote-name", representative.name));
  card.append(state, titleGroup, usage(googleServices(remote).find(service => service.provider === "drive") ?? remote));
  card.title = `Double-click to configure ${remote.name} (${remote.providerLabel}). Drag to move this remote.`;
  card.addEventListener("dblclick", event => {
    if ((event.target as HTMLElement).closest(".row-control")) return;
    void showRemoteConfig(remote);
  });
  card.addEventListener("contextmenu", event => {
    void selectRemote(remote.id);
    const index = visibleRemotes().findIndex(candidate => sameRemoteCard(candidate, remote));
    showContextMenu(event, [
      { label: remote.mounted ? "Unmount" : "Mount", run: () => void changeRemoteMount(remote.id) },
      { label: "Open in file manager", enabled: remote.mounted, run: () => void openMountedFolder(remote.id, "") },
      { label: "Open in web", run: () => void openRemoteWeb(remote.id) },
      { separator: true },
      { label: "Config", run: () => void showRemoteConfig(remote) },
      { label: "Move up", enabled: remoteState.sortMode === "manual" && !remoteState.sortReverse && index > 0, run: () => moveSelectedRemote(-1) },
      { label: "Move down", enabled: remoteState.sortMode === "manual" && !remoteState.sortReverse && index >= 0 && index < visibleRemotes().length - 1, run: () => moveSelectedRemote(1) },
      { separator: true },
      ...(OAUTH_REMOTE_TYPES.has(remote.provider) || remote.provider === "iclouddrive" ? [{ label: "Reauthenticate", run: () => void reauthenticateFromMenu(remote.id) }] : []),
    ]);
  });
  card.addEventListener("pointerenter", () => {
    if (!hoverSelects() || remote.id === remoteState.target) return;
    void selectRemote(remote.id, true);
  });
  card.addEventListener("click", () => void selectRemote(remote.id));
  card.addEventListener("focus", () => void selectRemote(remote.id));
  card.addEventListener("dragstart", event => {
    draggedRemote = remote.id;
    event.dataTransfer?.setData("text/plain", remote.id);
    if (event.dataTransfer) event.dataTransfer.effectAllowed = "move";
  });
  card.addEventListener("dragover", event => {
    if (!draggedRemote || draggedRemote === remote.id) return;
    event.preventDefault();
    card.classList.add("drop-target");
    card.title = `Move ${remoteById(draggedRemote)?.name ?? "remote"} here`;
  });
  card.addEventListener("dragleave", () => card.classList.remove("drop-target"));
  card.addEventListener("drop", event => {
    event.preventDefault();
    card.classList.remove("drop-target");
    const source = draggedRemote || event.dataTransfer?.getData("text/plain") || "";
    const cards = [...visibleRemotes()];
    const from = cards.findIndex(candidate => isOnCard(candidate, source));
    const to = cards.findIndex(candidate => sameRemoteCard(candidate, remote));
    if (from >= 0 && to >= 0 && from !== to) {
      const reordered = cards;
      const [moved] = reordered.splice(from, 1);
      reordered.splice(to, 0, moved);
      remoteState.all = reordered.flatMap(card => googleServices(card));
      persistRemoteOrder();
      renderRemoteList();
      scheduleNativeLayout(0);
    }
    draggedRemote = "";
  });
  card.addEventListener("dragend", () => { draggedRemote = ""; card.classList.remove("drop-target"); });
  return card;
}

async function reauthenticateFromMenu(remoteId: string): Promise<void> {
  const signedIn = await signInToRemote(remoteId);
  if (signedIn && browserState.remoteId === remoteId) await refreshFolder();
}

function clearRemoteSignIn(remoteIds: string[]): void {
  for (const id of remoteIds) {
    clearRemoteProblems(id);
  }
  renderRemoteList();
}

export async function signInToRemote(remoteId: string): Promise<boolean> {
  if (pendingReauthentication.has(remoteId)) return false;
  pendingReauthentication.add(remoteId);
  browserAuthWaiting += 1;
  try {
    if (remoteById(remoteId)?.provider === "iclouddrive") {
      if (!await runRemoteConfigWizard(remoteId)) return false;
      remoteState.all = await listRemotes();
    } else {
      await reauthenticateRemote(remoteId);
    }
    const remote = remoteById(remoteId);
    const authenticated = remote?.provider === "iclouddrive" ? googleServices(remote) : [];
    const ids = [remoteId, ...authenticated.map(service => service.id)];
    clearRemoteSignIn(ids);
    void emitRemoteAuthenticated(ids).catch(console.error);
    return true;
  } catch (error) {
    const failure = describeRemoteFailure(error);
    if (!failure.silent) {
      const attention = {
        remoteId,
        failure: { kind: failure.signIn ? SIGN_IN_REQUIRED : null, message: failure.message },
        signInAttempt: true,
      };
      applyRemoteAttention(attention);
      void emitRemoteAttention(attention).catch(console.error);
    }
    return false;
  } finally {
    pendingReauthentication.delete(remoteId);
    browserAuthWaiting -= 1;
    hideBrowserAuthNotice();
  }
}

export async function changeRemoteMount(remoteId: string, interactive = true): Promise<boolean> {
  if (licenseLocked()) { void openLicense(); return false; }
  if (remoteState.pendingMounts.has(remoteId)) return false;
  remoteState.pendingMounts.add(remoteId);
  remoteState.errors.delete(remoteId);
  renderRemoteList();
  let retryAfterAuthentication = false;
  let needsSignIn = false;
  try {
    const mounted = await toggleRemoteMount(remoteId);
    updateRemote(remoteId, { mounted });
    renderRemoteList();
    void refreshNativeTrayMenu();
    if (browserState.remoteId === remoteId) renderBrowserOnly();
  } catch (error) {
    const failure = describeRemoteFailure(error);
    const remote = remoteById(remoteId);
    if (!failure.silent) remoteState.errors.set(remoteId, failure.message);
    if (failure.signIn) {
      needsSignIn = true;
      remoteState.needSignIn.add(remoteId);
      if (browserState.remoteId === remoteId) applyBrowserFolderView({ reveal: false });
      if (interactive && remote) {
        const canSignIn = OAUTH_REMOTE_TYPES.has(remote.provider) || remote.provider === "iclouddrive";
        if (await confirmOwned("Sign in required", `${remote.name} (${remote.providerLabel}) needs to be signed in.`, canSignIn ? "Sign in" : "Settings")) {
          if (canSignIn) retryAfterAuthentication = await signInToRemote(remoteId);
          else await showRemoteConfig(remote);
        }
      }
    } else if (interactive && !failure.silent) await showError("Mount remote", error);
  } finally {
    remoteState.pendingMounts.delete(remoteId);
    renderRemoteList();
  }
  if (retryAfterAuthentication) return changeRemoteMount(remoteId, false);
  return needsSignIn;
}

const REMOTE_AUTH_FIELDS: Record<string, readonly string[]> = {
  drive: ["client_id", "client_secret", "scope"], gphotos: ["client_id", "client_secret", "read_only"],
  onedrive: ["region", "drive_id", "drive_type"], s3: ["provider", "region", "env_auth", "endpoint", "access_key_id", "secret_access_key", "session_token"],
  webdav: ["url", "vendor", "user", "pass", "bearer_token"], koofr: ["provider", "user", "password"],
  protondrive: ["username", "password", "2fa", "otp_secret_key", "mailbox_password"], iclouddrive: ["service", "apple_id", "password", "trust_token", "cookies"],
  mega: ["user", "pass", "2fa"],
};

async function prepareGoogleAccount(remoteId: string, authenticate = false): Promise<void> {
  const ids = await ensureGooglePair(remoteId);
  remoteState.all = await listRemotes();
  renderRemoteList();
  if (!authenticate) return;
  for (const id of ids) {
    const service = remoteById(id);
    if (service?.configured !== false) continue;
    const settings = await loadRemoteConfig(id);
    try { if (!await runRemoteConfigWizard(id, settings.fields.config_is_local !== "false")) break; }
    catch (error) { await showError("Google sign-in", error); }
    remoteState.all = await listRemotes();
  }
}

export async function switchGoogleService(remote: Remote): Promise<void> {
  if (isBrowserWindow) { await requestGoogleService(remote.id); return; }
  if (licenseLocked()) return;
  try {
    if (remote.configured === false) {
      const config = await loadRemoteConfig(remote.id);
      if (!await runRemoteConfigWizard(remote.id, config.fields.config_is_local !== "false")) return;
      remoteState.all = await listRemotes();
    }
    await selectRemote(remote.id);
    renderRemoteList(); renderBrowserOnly();
  } catch (error) { await showError("Open service", error); }
}

export async function showRemoteConfig(remote: Remote): Promise<void> {
  if (isGoogle(remote)) {
    try { await prepareGoogleAccount(remote.id); remote = remoteById(remote.id) ?? remote; }
    catch (error) { await showError("Google setup", error); return; }
  }
  let config;
  try { config = await loadRemoteConfig(remote.id); } catch (error) { await showError("Remote settings", error); return; }
  if (isGoogle(remote) && remote.googleGroup && googleServices(remote).length > 1) {
    try {
      const services = googleServices(remote);
      const configs = await Promise.all(services.map(service => loadRemoteConfig(service.id)));
      const result = await openGoogleAccountDialog(configs, {
        save: async requests => {
          const changes = requests.map(request => {
            const previous = configs.find(config => config.id === request.remoteId)!;
            const authFields = new Set([...(REMOTE_AUTH_FIELDS[previous.provider] ?? []), "client_id", "client_secret", "config_is_local", "mountlet_google_account", "team_drive"]);
            const authChanged = request.oauthClient !== previous.oauthClient || Object.entries(request.fields).some(([key, value]) => authFields.has(key)
              && (!["client_id", "client_secret"].includes(key) || request.oauthClient === "custom")
              && authenticationFieldChanged(value, previous.fields[key] ?? "", previous.secretFields.includes(key)));
            const changed = authChanged || request.alias !== previous.alias || request.mountPath !== previous.mountPath
              || request.remotePath !== previous.remotePath || request.mountFlags !== previous.mountFlags
              || Object.entries(request.fields).some(([key, value]) => value !== previous.fields[key]);
            return { request, previous, authChanged, remount: changed && (services.find(service => service.id === request.remoteId)?.mounted ?? false) };
          });
          if (changes.some(change => change.authChanged) && !await confirmOwned("Authentication changed", "Save and sign in to the changed Google services?", "Continue")) return null;
          if (changes.some(change => change.remount) && !await confirmOwned("Remount remote?", "Unmount, save, and mount the changed Google services again?", "Continue")) return null;
          for (const change of changes) if (change.remount) await toggleRemoteMount(change.request.remoteId);
          let selected = remote.id;
          for (const change of changes) {
            const id = await saveRemoteConfig(change.request);
            if (change.previous.id === remote.id) selected = id;
            if (change.authChanged) await runRemoteConfigWizard(id, change.request.fields.config_is_local !== "false");
            if (change.remount) await toggleRemoteMount(id);
          }
          remoteState.all = await listRemotes(); renderRemoteList(); return selected;
        },
        remove: async () => {
          if (!await confirmOwned("Delete remote?", "Remove this Google account's Drive and Photos from Mountlet? Cloud files are not deleted.", "Delete")) return false;
          for (const service of services) if (service.mounted) await toggleRemoteMount(service.id);
          for (const service of services) await deleteRemote(service.id);
          remoteState.all = await listRemotes(); showNoRemote(); render();
          if (remoteState.all[0]) await selectRemote(remoteState.all[0].id); return true;
        },
      });
      if (result) await selectRemote(result);
    } catch (error) { await showError("Google settings", error); }
    return;
  }
  const result = await openAddRemoteDialog({ edit: {
    config,
    save: async request => {
      const hasOAuth = OAUTH_REMOTE_TYPES.has(config.provider);
      if (hasOAuth && request.oauthClient === "custom" && !request.fields.client_id?.trim()) throw new Error("Enter a custom client ID.");
      const mountChanged = request.alias.trim() !== config.alias || request.mountPath.trim() !== config.mountPath
        || request.remotePath.trim().replace(/^\/+|\/+$/g, "") !== config.remotePath
        || request.mountFlags.split(/\s+/).filter(Boolean).sort().join(" ") !== config.mountFlags.split(/\s+/).filter(Boolean).sort().join(" ");
      const authFields = new Set(REMOTE_AUTH_FIELDS[config.provider] ?? []);
      if (hasOAuth) for (const key of ["client_id", "client_secret", "config_is_local", "team_drive"]) authFields.add(key);
      const authChanged = (hasOAuth && request.oauthClient !== config.oauthClient) || Object.entries(request.fields).some(([key, value]) => authFields.has(key)
        && (!hasOAuth || !["client_id", "client_secret"].includes(key) || request.oauthClient === "custom")
        && authenticationFieldChanged(value, config.fields[key] ?? "", config.secretFields.includes(key)));
      if (authChanged && !await confirmOwned("Authentication changed", "Save and reauthenticate this remote?", "Continue")) return null;
      const remount = remote.mounted && (mountChanged || authChanged);
      if (remount && !await confirmOwned("Remount remote?", "Unmount, save, and mount this remote again?", "Continue")) return null;
      if (remount) await toggleRemoteMount(remote.id);
      const newId = await saveRemoteConfig(request);
      if (authChanged) await runRemoteConfigWizard(newId, request.fields.config_is_local !== "false");
      if (remount) await toggleRemoteMount(newId);
      remoteState.all = await listRemotes(); renderRemoteList();
      return newId;
    },
    remove: async () => {
      const services = googleServices(remote);
      if (!await confirmOwned("Delete remote?", remote.googleGroup ? "Remove both services for this account from Mountlet? Cloud files are not deleted." : "Remove this remote from Mountlet? Cloud files are not deleted.", "Delete")) return false;
      // Unmount all members before deleting any config, so a failed unmount
      // cannot leave half of the account's settings removed.
      for (const service of services) if (service.mounted) await toggleRemoteMount(service.id);
      for (const service of services) await deleteRemote(service.id);
      remoteState.all = await listRemotes();
      showNoRemote(); render();
      if (remoteState.all[0]) await selectRemote(remoteState.all[0].id);
      return true;
    },
  } });
  if (result && result !== "external") await selectRemote(result.remoteId);
}
function startRemoteTutorial(): void {
  startTutorial(() => void showAddRemote(true));
}

async function showAddRemote(tutorial = tutorialIsActive()): Promise<void> {
  hideTutorial();
  const result = await openAddRemoteDialog({ tutorial, onTutorialSkip: finishTutorial });
  if (!result) { if (tutorial && tutorialIsActive()) startRemoteTutorial(); return; }
  remoteState.all = await listRemotes();
  if (result === "external") {
    render();
    if (tutorial) finishTutorial();
    return;
  }
  remoteState.target = ""; ++browserState.selectionGeneration;
  remoteState.active = browserState.remoteId = result.remoteId;
  render();
  const created = remoteById(result.remoteId);
  if (OAUTH_REMOTE_TYPES.has(result.provider)) {
    if (result.provider === "drive" || result.provider === "gphotos") {
      await prepareGoogleAccount(result.remoteId, true).catch(error => showError("Google setup", error));
    } else await runRemoteConfigWizard(result.remoteId, result.localAuth).catch(error => showError("Authenticate remote", error));
  } else if (created) {
    await showRemoteConfig(created);
  }
  remoteState.all = await listRemotes();
  render();
  if (remoteState.all.some(remote => remote.id === result.remoteId)) await selectRemote(result.remoteId);
  if (result.mountAfter && remoteById(result.remoteId)?.configured !== false) await changeRemoteMount(result.remoteId);
  if (tutorial) finishTutorial();
}

function selectAdjacentRemote(delta: number): void {
  suppressRemoteHover();
  const visible = visibleRemotes();
  if (!visible.length) return;
  const current = visible.findIndex(remote => isOnCard(remote, remoteState.active));
  const index = Math.min(visible.length - 1, Math.max(0, (current < 0 ? 0 : current) + delta));
  const card = document.querySelector<HTMLElement>(`.remote-card[data-remote-id="${CSS.escape(visible[index].id)}"]`);
  card?.focus({ preventScroll: true });
  card?.scrollIntoView({ block: "nearest" });
}

function moveSelectedRemote(delta: number): void {
  if (remoteState.sortMode !== "manual" || remoteState.sortReverse) return;
  const cards = [...visibleRemotes()];
  const from = cards.findIndex(remote => isOnCard(remote, remoteState.active));
  const to = Math.min(cards.length - 1, Math.max(0, from + delta));
  if (from < 0 || from === to) return;
  const [moved] = cards.splice(from, 1);
  cards.splice(to, 0, moved);
  remoteState.all = cards.flatMap(card => googleServices(card));
  persistRemoteOrder();
  renderGlobalResults();
  focusRemoteList();
  scheduleNativeLayout(0);
}

export function focusRemoteList(): void {
  if (isBrowserWindow) {
    void focusNativeWindow("main");
    return;
  }
  suppressRemoteHover();
  const cardId = visibleRemotes().find(remote => isOnCard(remote, remoteState.active))?.id ?? remoteState.active;
  document.querySelector<HTMLElement>(`.remote-card[data-remote-id="${CSS.escape(cardId)}"]`)?.focus({ preventScroll: true });
}

function focusBrowserList(): void {
  suppressRemoteHover();
  if (preferences.mode === "multiple" && !isBrowserWindow) {
    void focusNativeWindow("browser");
    return;
  }
  fileList?.focus();
}

function restoreFocusOwner(): void {
  const modal = document.querySelector<HTMLElement>(".modal-layer .modal-dialog");
  if (modal) {
    (modal.querySelector<HTMLElement>("button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled)") ?? modal).focus({ preventScroll: true });
    return;
  }
  if (parkedFocusOwner) {
    lastFocusOwner = parkedFocusOwner;
    parkedFocusOwner = null;
  }
  if (lastFocusOwner === "remote-search") { focusSearchField("remote"); return; }
  if (lastFocusOwner === "global-search") { focusSearchField("global"); return; }
  if (isBrowserWindow || lastFocusOwner === "browser") fileList?.focus();
  else focusRemoteList();
}

function scheduleFocusRestore(forceMain = false): void {
  if (forceMain && !isBrowserWindow) {
    lastFocusOwner = "main";
    parkedFocusOwner = "main";
  }
  restoreFocusOwner();
  syncFocusChrome();
}

function renderRemotePane(): HTMLElement {
  const pane = element("section", "remote-pane");
  if (!licenseState.checking && licenseState.current && licenseState.current.state !== "licensed") {
    const purchase = element("div", "purchase-row"); const button = element("button", "primary purchase-button", "Buy license");
    button.title = "Open the Mountlet license purchase page."; button.addEventListener("click", () => void openExternal("https://mountlet.app/#pricing")); purchase.append(button); pane.append(purchase);
  }
  pane.append(renderToolbar());
  const searchRow = element("div", "search-row");
  const search = element("input", "search-input") as HTMLInputElement;
  search.type = "search";
  search.placeholder = "Search all remotes";
  search.value = searchState.global.query;
  search.addEventListener("input", () => {
    const wasActive = searchIsActive("global");
    searchState.global.query = search.value;
    searchState.global.loading = searchIsActive("global");
    renderRemoteList();
    renderGlobalResults();
    scheduleSearch("global");
    if (wasActive !== searchIsActive("global")) scheduleNativeLayout(0);
  });
  search.addEventListener("keydown", event => {
    if (event.key === "ArrowDown") {
      if (searchHasResults("global")) moveGlobalSearchSelection(1);
      else selectAdjacentRemote(1);
      event.preventDefault();
    }
    if (event.key === "ArrowUp") {
      if (searchHasResults("global")) moveGlobalSearchSelection(-1);
      else selectAdjacentRemote(-1);
      event.preventDefault();
    }
    if (event.key === "Enter") {
      const result = searchHasResults("global") ? searchState.global.results[searchState.global.selected] : undefined;
      if (result) void openSearchResult(result);
      event.preventDefault();
    }
    if (event.key === "Escape") {
      focusRemoteList();
      event.preventDefault();
    }
  });
  const searchIcon = chromeIcon("ui-search.svg", "search-symbol");
  const searchStatus = element("span", "global-search-status");
  searchRow.append(searchIcon, search, searchStatus);
  pane.append(searchRow);
  if (licenseLocked()) pane.append(element("div", "license-lock-banner", licenseState.checking ? "Checking license…" : licenseState.current?.summary || "A license is required to continue."));
  const results = element("div", "global-results");
  results.id = "global-results";
  pane.append(results);
  const list = element("div", "remote-list");
  list.id = "remote-list";
  list.setAttribute("aria-label", "Configured remotes");
  list.addEventListener("pointerleave", () => void selectRemote(remoteState.active, true));
  pane.append(list);
  const footer = element("footer", "main-footer");
  footer.id = "main-footer";
  pane.append(footer);
  queueMicrotask(() => { renderRemoteList(); renderGlobalResults(); renderFooter(); });
  return pane;
}

function renderRemoteList(): void {
  const list = document.querySelector<HTMLDivElement>("#remote-list");
  if (!list) return;
  list.replaceChildren(...visibleRemotes().map(remoteCard));
}

function renderGlobalResults(): void {
  const list = document.querySelector<HTMLDivElement>("#global-results");
  const status = document.querySelector<HTMLElement>(".global-search-status");
  if (!list || !status) return;
  const query = searchState.global.query.trim();
  list.classList.toggle("active", Boolean(query));
  if (!query) { list.replaceChildren(); status.textContent = ""; return; }
  const header = element("div", "search-result-header");
  header.append(element("span", "", "Name"), element("span", "", "Remote"));
  if (searchState.global.loading) {
    list.replaceChildren(header);
    status.textContent = "Searching…";
    return;
  }
  const capped = searchState.global.results.length > searchState.global.limit;
  const rows: HTMLElement[] = searchState.global.results.slice(0, searchState.global.limit).map((result, index) => {
    const remote = remoteById(result.remoteId);
    const row = element("button", `search-result quality-${result.quality}${index === searchState.global.selected ? " selected" : ""}`);
    row.type = "button";
    row.tabIndex = -1;
    row.dataset.resultIndex = String(index);
    const text = element("span", "search-result-text");
    text.append(element("span", "", result.name));
    const remoteCell = element("span", "search-result-remote");
    if (remote) remoteCell.append(providerIcon(remote.provider, remote.providerLabel));
    remoteCell.append(element("span", "", remote?.name || result.remoteDisplay));
    row.append(text, remoteCell);
    row.addEventListener("pointerenter", () => {
      if (!hoverSelects()) return;
      setGlobalSearchSelection(index);
      void previewGlobalSearchResult(result);
    });
    row.addEventListener("focus", () => {
      setGlobalSearchSelection(index);
      void previewGlobalSearchResult(result);
    });
    row.addEventListener("click", () => void openSearchResult(result));
    return row;
  });
  list.replaceChildren(header, ...rows);
  const count = Math.min(searchState.global.limit, searchState.global.results.length);
  status.textContent = `${count}${capped ? "+" : ""} result${count === 1 ? "" : "s"}`;
}

function visibleRemotes(): readonly Remote[] { return googleCards(remoteState.all); }

export function googleServices(remote: Remote): readonly Remote[] {
  return remote.googleGroup ? remoteState.all.filter(candidate => sameRemoteCard(candidate, remote)).sort((a, b) => Number(b.provider === "drive") - Number(a.provider === "drive")) : [remote];
}

function googleCardService(remote: Remote): Remote {
  if (!remote.googleGroup) return remote;
  const active = remoteById(remoteState.active);
  if (sameRemoteCard(active, remote)) return active!;
  const saved = localStorage.getItem(`mountlet-google-service:${remote.googleGroup}`);
  return googleServices(remote).find(service => service.id === saved) ?? remote;
}

function moveGlobalSearchSelection(delta: number): void {
  const count = Math.min(searchState.global.limit, searchState.global.results.length);
  if (!count) return;
  setGlobalSearchSelection(Math.min(count - 1, Math.max(0, searchState.global.selected + delta)));
  const result = searchState.global.results[searchState.global.selected];
  if (result) void previewGlobalSearchResult(result);
}

function setGlobalSearchSelection(index: number): void {
  searchState.global.selected = index;
  document.querySelectorAll<HTMLElement>(".search-result").forEach(row => {
    row.classList.toggle("selected", Number(row.dataset.resultIndex) === index);
  });
  document.querySelector<HTMLElement>(`.search-result[data-result-index="${index}"]`)?.scrollIntoView({ block: "nearest" });
}

async function revealSearchResult(result: SearchEntry, focusBrowser: boolean): Promise<void> {
  const generation = ++globalPreviewGeneration;
  ++browserState.selectionGeneration;
  remoteState.target = result.remoteId;
  remoteState.active = result.remoteId;
  showFolder(result.remoteId, result.parentPath);
  localStorage.setItem(`mountlet-path:${result.remoteId}`, result.parentPath);
  localStorage.setItem(`mountlet-selection:${result.remoteId}:${result.parentPath}`, result.path);
  localStorage.removeItem(`mountlet-selection-index:${result.remoteId}:${result.parentPath}`);
  await persistBrowserFolder(result.remoteId, result.parentPath, result.path, 0);
  renderRemoteList();
  if (!browserState.snapshot) await loadSnapshot();
  if (generation !== globalPreviewGeneration) return;
  applyBrowserFolderView({ keepFocus: focusBrowser, reveal: true });
  if (focusBrowser) suppressRemoteHover();
  if (isBrowserWindow) {
    await rememberBrowserState(browserState.remoteId, browserState.path);
    if (focusBrowser) fileList?.focus();
  } else if (preferences.mode === "multiple") {
    await emitBrowserState(browserState.remoteId, browserState.path, focusBrowser);
    if (focusBrowser) await focusNativeWindow("browser");
  } else if (focusBrowser) {
    fileList?.focus();
  }
  scheduleNativeLayout(0);
}

async function previewGlobalSearchResult(result: SearchEntry): Promise<void> {
  await revealSearchResult(result, false);
}

export function scheduleSearch(scope: SearchScope): void {
  const search = searchState[scope];
  const show = scope === "global" ? renderGlobalResults : renderRemoteSearchResults;
  window.clearTimeout(search.timer);
  const generation = ++search.generation;
  const query = search.query.trim();
  if (!query) { finishSearch(scope, []); show(); return; }
  search.timer = window.setTimeout(async () => {
    const results = await searchIndex(query, scope === "remote" ? browserState.remoteId : null, search.limit).catch(() => null);
    if (generation !== search.generation) return;
    if (results) search.selected = 0;
    finishSearch(scope, results ?? []);
    show();
  }, 120);
}

function renderFooter(): void {
  const footer = document.querySelector<HTMLElement>("#main-footer");
  if (!footer) return;
  const add = actionIcon("＋", "Add remote");
  add.dataset.tutorial = "add-remote";
  if (tutorialIsActive()) add.classList.add("tutorial-highlight");
  add.addEventListener("click", () => void showAddRemote());
  const zoom = element("div", "zoom-controls");
  const minus = actionIcon("−", "Zoom out");
  minus.addEventListener("click", () => setZoom(-1));
  const label = element("span", "zoom-label", `${Math.round(zoomFactor(preferences.zoomStep) * 100)}%`);
  const plus = actionIcon("＋", "Zoom in");
  plus.addEventListener("click", () => setZoom(1));
  const reset = element("button", "zoom-reset", "Reset");
  reset.addEventListener("click", resetZoom);
  zoom.append(minus, label, plus, reset);
  footer.replaceChildren(add, element("span", "build-label", "Local source"), zoom);
}

document.addEventListener("visibilitychange", () => {
  if (document.hidden) return;
  if (tutorialIsActive() && !document.querySelector(".modal-layer")) startRemoteTutorial();
  else restoreFocusOwner();
});

document.addEventListener("mountlet-resize", () => fileList?.paint());

export function renderRemoteSearchResults(): void {
  const list = document.querySelector<HTMLElement>("#remote-search-results");
  const status = document.querySelector<HTMLElement>(".remote-search-status");
  if (!list || !status) return;
  const query = searchState.remote.query.trim();
  list.classList.toggle("active", Boolean(query));
  if (!query) { list.replaceChildren(); status.textContent = ""; return; }
  const header = element("div", "remote-search-header");
  header.append(element("span", "", "Name"), element("span", "", "Path"), element("span", "", "Modified"));
  if (searchState.remote.loading) { list.replaceChildren(header); status.textContent = "Searching…"; return; }
  const rows = searchState.remote.results.slice(0, searchState.remote.limit).map((result, index) => {
    const row = element("button", `remote-search-result quality-${result.quality}${index === searchState.remote.selected ? " selected" : ""}`);
    row.type = "button";
    row.tabIndex = -1;
    row.dataset.resultIndex = String(index);
    row.append(element("span", "", result.name), element("span", "", result.parentPath || "Remote root"), element("span", "", result.modified));
    row.addEventListener("pointerenter", () => { setRemoteSearchSelection(index); void previewRemoteSearchResult(result, false); });
    row.addEventListener("focus", () => { setRemoteSearchSelection(index); void previewRemoteSearchResult(result, false); });
    row.addEventListener("click", () => void previewRemoteSearchResult(result, true));
    return row;
  });
  list.replaceChildren(header, ...rows);
  const count = Math.min(searchState.remote.limit, searchState.remote.results.length);
  status.textContent = `${count}${searchState.remote.results.length > searchState.remote.limit ? "+" : ""} indexed result${count === 1 ? "" : "s"}`;
}

function setRemoteSearchSelection(index: number): void {
  searchState.remote.selected = index;
  document.querySelectorAll<HTMLElement>(".remote-search-result").forEach(row => row.classList.toggle("selected", Number(row.dataset.resultIndex) === index));
  document.querySelector<HTMLElement>(`.remote-search-result[data-result-index="${index}"]`)?.scrollIntoView({ block: "nearest" });
}

export function moveRemoteSearchSelection(delta: number): void {
  const count = Math.min(searchState.remote.limit, searchState.remote.results.length);
  if (!count) return;
  setRemoteSearchSelection(Math.min(count - 1, Math.max(0, searchState.remote.selected + delta)));
  const result = searchState.remote.results[searchState.remote.selected];
  if (result) void previewRemoteSearchResult(result, false);
}

export async function previewRemoteSearchResult(result: SearchEntry, focusBrowser: boolean): Promise<void> {
  await revealSearchResult(result, focusBrowser);
}

async function openSearchResult(result: SearchEntry): Promise<void> {
  await revealSearchResult(result, true);
}

export function render(): void {
  if (isBrowserWindow) {
    app.replaceChildren(renderBrowserPane());
    app.className = "browser-only";
    syncFocusChrome();
    return;
  }
  const shell = element("main", `app-shell mode-${preferences.mode}`);
  shell.append(renderRemotePane());
  if (preferences.mode === "single" && !licenseLocked()) shell.append(renderBrowserPane());
  app.className = "";
  app.replaceChildren(shell);
  syncFocusChrome();
}

document.addEventListener("keydown", event => {
  if (event.defaultPrevented) return;
  if (document.querySelector(".modal-layer")) return;
  const target = event.target as HTMLElement | null;
  const editing = target?.matches("input, textarea, [contenteditable=true]");
  const inBrowser = Boolean(target?.closest("#browser-pane"));
  const inGlobalResults = Boolean(target?.closest("#global-results"));
  const inRemoteResults = Boolean(target?.closest("#remote-search-results"));
  if (!editing && isShortcut(event, "common_context_menu")) {
    const candidate = (isBrowserWindow || inBrowser)
      ? document.querySelector<HTMLElement>(`.file-row[data-index="${fileList?.currentIndex() ?? -1}"]`) ?? document.querySelector<HTMLElement>(".file-viewport")
      : document.querySelector<HTMLElement>(`.remote-card[data-remote-id="${CSS.escape(remoteState.active)}"]`);
    if (candidate) {
      const rect = candidate.getBoundingClientRect();
      candidate.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: rect.left + Math.min(24, rect.width / 2), clientY: rect.top + Math.min(24, rect.height / 2) }));
      event.preventDefault(); return;
    }
  }
  if (!isBrowserWindow && !editing && !inBrowser && isShortcut(event, "common_next")) {
    selectAdjacentRemote(1); event.preventDefault(); return;
  }
  if (!isBrowserWindow && !editing && !inBrowser && isShortcut(event, "common_previous")) {
    selectAdjacentRemote(-1); event.preventDefault(); return;
  }
  if (!isBrowserWindow && !editing && !inBrowser && ((event.shiftKey && event.key === "ArrowDown") || isShortcut(event, "remote_move_down"))) {
    moveSelectedRemote(1); event.preventDefault(); return;
  }
  if (!isBrowserWindow && !editing && !inBrowser && ((event.shiftKey && event.key === "ArrowUp") || isShortcut(event, "remote_move_up"))) {
    moveSelectedRemote(-1); event.preventDefault(); return;
  }
  if (!isBrowserWindow && !editing && !inBrowser && event.key === "ArrowDown") {
    if (inGlobalResults && searchHasResults("global")) moveGlobalSearchSelection(1);
    else selectAdjacentRemote(1);
    event.preventDefault(); return;
  }
  if (!isBrowserWindow && !editing && !inBrowser && event.key === "ArrowUp") {
    if (inGlobalResults && searchHasResults("global")) moveGlobalSearchSelection(-1);
    else selectAdjacentRemote(-1);
    event.preventDefault(); return;
  }
  if ((isBrowserWindow || inBrowser) && !editing && inRemoteResults && event.key === "ArrowDown") {
    if (searchHasResults("remote")) moveRemoteSearchSelection(1);
    event.preventDefault(); return;
  }
  if ((isBrowserWindow || inBrowser) && !editing && inRemoteResults && event.key === "ArrowUp") {
    if (searchHasResults("remote")) moveRemoteSearchSelection(-1);
    event.preventDefault(); return;
  }
  if (!editing && isShortcut(event, "common_search")) {
    const wantRemote = isBrowserWindow || inBrowser;
    if (focusSearchField(wantRemote ? "remote" : "global")) { event.preventDefault(); return; }
  }
  if ((isBrowserWindow || inBrowser) && !editing && isShortcut(event, "browser_switch_pane")) {
    if (directionPointsToMain(event.key)) focusRemoteList();
    event.preventDefault(); return;
  }
  if (!isBrowserWindow && !editing && !inBrowser && isShortcut(event, "remote_switch_pane")) {
    if (directionPointsToBrowser(event.key)) focusBrowserList();
    event.preventDefault(); return;
  }
  if (!isBrowserWindow && !editing && !inBrowser && isShortcut(event, "remote_enter_browser")) {
    focusBrowserList(); event.preventDefault(); return;
  }
  if (!isBrowserWindow && !editing && !inBrowser && isShortcut(event, "remote_toggle_mount")) {
    if (remoteState.active) void changeRemoteMount(remoteState.active); event.preventDefault(); return;
  }
  if (!isBrowserWindow && !editing && !inBrowser && isShortcut(event, "remote_config")) {
    const remote = remoteById(remoteState.active); if (remote) void showRemoteConfig(remote); event.preventDefault(); return;
  }
  if (!isBrowserWindow && !editing && !inBrowser && isShortcut(event, "remote_open_browser")) {
    if (remoteState.active) void openRemoteWeb(remoteState.active); event.preventDefault(); return;
  }
  if (isShortcut(event, "common_zoom_in")) { setZoom(1); event.preventDefault(); return; }
  if (isShortcut(event, "common_zoom_out")) { setZoom(-1); event.preventDefault(); return; }
  if (isShortcut(event, "common_zoom_reset")) { resetZoom(); event.preventDefault(); return; }
  if (isShortcut(event, "common_cycle_theme")) { cycleTheme(); event.preventDefault(); }
});

document.addEventListener("wheel", event => {
  if (!event.ctrlKey) return;
  setZoom(event.deltaY < 0 ? 1 : -1);
  event.preventDefault();
}, { passive: false });

document.addEventListener("mousedown", event => {
  if (isBrowserWindow) return;
  const target = event.target as HTMLElement | null;
  if (target?.closest(".icon-button, .source-button, .menu-button, .zoom-label")) event.preventDefault();
});

document.addEventListener("focusin", event => rememberFocusOwner(event.target));
window.addEventListener("blur", () => {
  parkedFocusOwner = lastFocusOwner;
  syncFocusChrome();
});

window.addEventListener("focus", () => {
  syncFocusChrome();
  if (document.querySelector(".modal-layer")) return;
  window.clearTimeout(focusRefreshTimer);
  focusRefreshTimer = window.setTimeout(() => {
    if (!browserState.remoteId || browserState.loading || !document.querySelector("#browser-pane")) return;
    const remoteId = browserState.remoteId;
    const path = browserState.path;
    void invalidateFolder(remoteId, path)
      .then(() => listFolder(remoteId, path))
      .catch(() => undefined);
  }, 250);
  restoreFocusOwner();
});


async function ensurePrerequisites(): Promise<boolean> {
  const items = await checkPrerequisites();
  if (items.find(item => item.key === "rclone")?.ready) return true;
  document.querySelector(".modal-layer")?.remove();
  const layer = element("div", "modal-layer");
  const dialog = element("section", "modal-dialog");
  dialog.setAttribute("role", "dialog");
  dialog.setAttribute("aria-modal", "true");
  dialog.append(element("h2", "", "Prepare Mountlet"));
  dialog.append(element("p", "add-remote-help", "Mountlet needs rclone to access cloud storage. Filesystem mount support is optional and only needed for native folders."));
  const rows = element("div", "prerequisite-rows");
  dialog.append(rows);
  const actions = element("div", "dialog-actions");
  const recheck = element("button", "", "Check again");
  const close = element("button", "primary", "Close");
  actions.append(recheck, close);
  dialog.append(actions);
  layer.append(dialog);
  document.body.append(layer);
  trapModalFocus(layer, dialog, close);
  let finished = false;
  const renderItems = (prereqs: Awaited<ReturnType<typeof checkPrerequisites>>) => {
    rows.replaceChildren();
    for (const item of prereqs) {
      const row = element("div", "settings-row");
      row.append(element("span", "settings-label", item.label));
      const status = element("span", "", item.ready ? "Ready" : (item.key === "rclone" ? item.detail : `Optional: ${item.detail}`));
      row.append(status);
      if (!item.ready) {
        const help = element("button", "", "Installation instructions");
        help.type = "button";
        help.addEventListener("click", () => void openExternal(item.helpUrl));
        row.append(help);
      }
      rows.append(row);
    }
  };
  const refresh = async () => {
    const prereqs = await checkPrerequisites();
    renderItems(prereqs);
    if (prereqs.find(item => item.key === "rclone")?.ready) {
      finished = true;
      layer.remove();
      return true;
    }
    return false;
  };
  await refresh();
  if (finished) return true;
  return await new Promise(resolve => {
    const timer = window.setInterval(() => { void refresh().then(ready => { if (ready) { window.clearInterval(timer); resolve(true); } }); }, 1000);
    recheck.addEventListener("click", () => void refresh().then(ready => { if (ready) { window.clearInterval(timer); resolve(true); } }));
    close.addEventListener("click", () => { window.clearInterval(timer); layer.remove(); resolve(false); });
  });
}

/** Exercise real row events and asynchronous preview cancellation without cloud accounts. */
async function checkRemoteHoverSelection(mode: Preferences["mode"]): Promise<void> {
  preferences.mode = mode;
  remoteState.all = ["a", "b", "c"].map(id => ({
    id: `mountlet-smoke-${id}`, name: `Smoke ${id}`, provider: "drive", providerLabel: "Drive",
    mounted: false, usedBytes: null, totalBytes: null,
  }));
  const [a, b, c] = remoteState.all.map(remote => remote.id);
  for (const remote of remoteState.all) await persistBrowserPath(remote.id, `folder-${remote.id}`);
  remoteState.active = browserState.remoteId = a;
  browserState.path = rememberedFolderPath(a);
  render();
  await Promise.resolve();
  const list = document.querySelector<HTMLElement>("#remote-list")!;
  const card = (id: string) => list.querySelector<HTMLButtonElement>(`[data-remote-id="${id}"]`)!;
  const settle = async (id: string) => {
    if (remoteState.target !== id) throw new Error(`Remote event did not request ${id}`);
    await bounded(currentSelection(), 8000, `Remote preview did not settle on ${id}`);
    if (browserState.remoteId !== id || browserState.loading) throw new Error(`Remote preview did not finish on ${id}`);
    if (mode === "multiple") {
      const state = await getBrowserState();
      if (state?.remoteId !== id || state.path !== browserState.path) throw new Error("Separate browser preview did not follow the remote list");
    }
  };
  const assertState = (active: string, displayed: string) => {
    if (remoteState.active !== active || browserState.remoteId !== displayed || browserState.path !== `folder-${displayed}`
      || list.querySelector(".selected")?.getAttribute("data-remote-id") !== active
      || card(active).getAttribute("aria-current") !== "true") {
      throw new Error(`Remote selection mismatch: expected ${active}/${displayed}, got ${remoteState.active}/${browserState.remoteId}`);
    }
    const previewCard = list.querySelector<HTMLElement>(".previewing");
    if (active === displayed ? previewCard !== null : previewCard?.dataset.remoteId !== displayed) {
      throw new Error("Remote preview indicator did not match the displayed remote");
    }
    if (previewCard && (getComputedStyle(previewCard).outlineStyle !== "dashed"
      || !previewCard.hasAttribute("aria-description"))) throw new Error("Remote preview indicator is not visible or described");
  };
  armRemoteHover();
  card(b).dispatchEvent(new PointerEvent("pointerenter"));
  await settle(b);
  assertState(a, b);
  card(b).click();
  assertState(b, b);
  card(c).dispatchEvent(new PointerEvent("pointerenter"));
  await settle(c);
  assertState(b, c);
  list.dispatchEvent(new PointerEvent("pointerleave"));
  await settle(b);
  assertState(b, b);
  // Leave before memory loading completes: the late preview must not win.
  card(c).dispatchEvent(new PointerEvent("pointerenter"));
  list.dispatchEvent(new PointerEvent("pointerleave"));
  await selectRemote(b, true);
  await settle(b);
  assertState(b, b);
  // Return to the already displayed remote before the next preview starts.
  card(c).dispatchEvent(new PointerEvent("pointerenter"));
  card(b).dispatchEvent(new PointerEvent("pointerenter"));
  await settle(b);
  assertState(b, b);
  // Keyboard selection remains explicit and independent of mouse hover.
  card(a).focus();
  await settle(a);
  assertState(a, a);
  // Explicit Google links collapse only the row, never service IDs or paths.
  remoteState.all = remoteState.all.map((remote, index) => index < 2 ? {
    ...remote, provider: index === 0 ? "drive" : "gphotos", googleGroup: "smoke-google", configured: true,
  } : remote);
  render();
  // renderRemotePane populates the new list in a microtask after attachment.
  await Promise.resolve();
  if (document.querySelectorAll(".remote-card").length !== 2
    || document.querySelectorAll(`.remote-card[data-remote-id="${a}"] .provider-icon`).length !== 2) {
    throw new Error("Google services did not share a card with two web icons");
  }
  await switchGoogleService(remoteState.all[1]);
  if (browserState.remoteId !== b || browserState.path !== `folder-${b}`) throw new Error("Photos did not restore its own location");
  if (mode === "multiple" && (await getBrowserState())?.remoteId !== b) throw new Error("Detached browser did not switch Google services");
  await switchGoogleService(remoteState.all[0]);
  if (browserState.remoteId !== a || browserState.path !== `folder-${a}`) throw new Error("Drive did not restore its own location");
  localStorage.removeItem("mountlet-google-service:smoke-google");
  stopFolderPoll();
  remoteState.all = [];
  showNoRemote();
}

async function start(): Promise<void> {
  if (await startupSmokeEnabled() && !isBrowserWindow) {
    const checks: string[] = [];
    // Match normal startup: WebKit can suspend a hidden macOS webview while
    // the probe awaits native commands and timer-driven UI interactions.
    await showStartupWindows(); checks.push("startup-window-visible");
    await appVersion(); checks.push("app-version");
    await listRemotes(); checks.push("remote-state");
    const smokePreferences = await loadPreferences(); checks.push("preferences");
    const smokeSettings = await loadAppSettings(); checks.push("settings");
    if (!smokePreferences || smokePreferences.mode !== smokeSettings.windowMode || smokePreferences.theme !== smokeSettings.theme) {
      throw new Error("UI preferences did not use the app settings source");
    }
    checks.push("settings-compatibility");
    await loadShortcuts(); checks.push("shortcuts");
    await bounded(licenseStatus(), 15000, "License status did not respond"); checks.push("license");
    await bounded(bugReportPreview("bug", "Startup behavior probe", "", true), 8000, "Report preview did not respond"); checks.push("report-preview");
    const isMac = navigator.userAgent.includes("Macintosh");
    if (!isMac) {
      await desktopHints(); checks.push("desktop-hints");
      const attempts = navigator.userAgent.includes("Windows") ? 3 : 1;
      for (let attempt = 0; attempt < attempts; attempt += 1) await checkPrerequisites();
      checks.push("prerequisites");
    }
    await refreshNativeTrayMenu(); checks.push("tray-menu");
    await checkRemoteSettingsForm(); checks.push("remote-settings-fields");
    await checkRemoteHoverSelection("single");
    await checkRemoteHoverSelection("multiple");
    checks.push("remote-hover-selection");
    const addRemoteResult = openAddRemoteDialog();
    let addRemoteDialog: HTMLElement | null = null;
    for (let attempt = 0; attempt < 400 && !addRemoteDialog; attempt += 1) {
      await new Promise(resolve => window.setTimeout(resolve, 25));
      addRemoteDialog = document.querySelector<HTMLElement>(".remote-config-dialog");
    }
    if (!addRemoteDialog) throw new Error("Add Remote did not open");
    const row = (label: string): HTMLLabelElement => {
      const match = Array.from(addRemoteDialog!.querySelectorAll<HTMLLabelElement>("label.settings-row"))
        .find(candidate => candidate.querySelector(".settings-label")?.textContent === label);
      if (!match) throw new Error(`Add Remote is missing ${label}`);
      return match;
    };
    const providerField = row("Provider").querySelector("select") as HTMLSelectElement;
    const credentialField = row("OAuth client").querySelector("select") as HTMLSelectElement;
    const clientIdRow = row("Client ID");
    const clientSecretRow = row("Client secret");
    const s3ProviderRow = row("S3 provider");
    if (getComputedStyle(s3ProviderRow).display !== "none") throw new Error("Drive showed S3 fields");
    credentialField.value = "custom"; credentialField.dispatchEvent(new Event("change"));
    if (getComputedStyle(clientIdRow).display === "none" || getComputedStyle(clientSecretRow).display === "none") throw new Error("Custom Drive client fields stayed hidden");
    credentialField.value = "rclone"; credentialField.dispatchEvent(new Event("change"));
    if (getComputedStyle(clientIdRow).display !== "none" || getComputedStyle(clientSecretRow).display !== "none") throw new Error("Existing Drive client showed custom credential fields");
    const reuseOption = new Option("Smoke test Drive credentials", "reuse:smoke-drive-source");
    const availability = await oauthClientAvailability();
    credentialField.add(reuseOption);
    for (const type of ["dropbox", "onedrive", "box", "pcloud"]) {
      credentialField.value = reuseOption.value;
      providerField.value = type; providerField.dispatchEvent(new Event("change"));
      if (credentialField.value !== defaultOAuthClient(type, availability) || !reuseOption.disabled || !reuseOption.hidden) throw new Error(`${type} offered Drive credential reuse`);
      if (row("OAuth client").hidden) throw new Error(`${type} hid its OAuth client selector`);
      credentialField.value = "custom"; credentialField.dispatchEvent(new Event("change"));
      if (clientIdRow.hidden || clientSecretRow.hidden) throw new Error(`${type} hid custom credentials`);
      credentialField.value = "rclone"; credentialField.dispatchEvent(new Event("change"));
      if (!clientIdRow.hidden || !clientSecretRow.hidden) throw new Error(`${type} showed default client credentials`);
    }
    providerField.value = "drive"; providerField.dispatchEvent(new Event("change"));
    if (reuseOption.disabled || reuseOption.hidden) throw new Error("Drive credential reuse stayed disabled");
    reuseOption.remove();
    providerField.value = "s3"; providerField.dispatchEvent(new Event("change"));
    if (getComputedStyle(s3ProviderRow).display === "none" || getComputedStyle(row("OAuth client")).display !== "none") throw new Error("S3 provider fields were not isolated");
    (addRemoteDialog.querySelector(".dialog-actions button") as HTMLButtonElement).click();
    await addRemoteResult;
    checks.push("add-remote-fields");
    app.replaceChildren(element("main", "startup-smoke", "Mountlet startup ready"));
    if (app.querySelector<HTMLElement>(".startup-smoke")?.textContent !== "Mountlet startup ready") {
      throw new Error("The production frontend did not render its startup probe");
    }
    checks.push("frontend-render");
    await completeStartupSmoke(checks);
    return;
  }
  await listenRestoreKeyboardFocus(firstShow => {
    if (tutorialIsActive() && !document.querySelector(".modal-layer")) startRemoteTutorial();
    scheduleFocusRestore(firstShow);
  });
  // Do not make native license, rclone, or network initialization a prerequisite
  // for seeing the application. The final layout pass below will resize and
  // reposition the already-visible window once settings have loaded.
  if (!isBrowserWindow) await showStartupWindows();
  const licenseRequest = licenseStatus();
  startupLicenseRequest = licenseRequest.then(status => {
    licenseState.checking = Boolean(status.state === "expired" && status.licenseKey);
    return resolveStartupLicense(status, refreshLicense);
  }).catch(() => null);
  const [saved, savedSettings, savedBrowserMemory, savedShortcuts, savedRegistrationOrder] = await Promise.all([loadPreferences(), loadAppSettings(), loadBrowserMemory(), loadShortcuts(), remoteRegistrationOrder()]);
  const savedLicense = await bounded(licenseRequest, 15000, "License status timed out.").catch(() => null);
  // Start daily renewal before prerequisites/listeners or any expired-license
  // dialog. The saved activation is checking, not missing, while HTTP runs.
  const startupLicense = startupLicenseRequest;
  remoteState.registrationOrder = savedRegistrationOrder;
  settingsState.saved = savedSettings;
  setBrowserMemory(savedBrowserMemory);
  settingsState.shortcuts = resolveShortcutSettings(savedShortcuts);
  licenseState.current = savedLicense;
  if (saved) Object.assign(preferences, saved);
  applyPreferences();
  if (licenseState.checking) {
    applyLicense(savedLicense);
    const renewed = await startupLicense;
    licenseState.checking = false;
    applyLicense(renewed);
  }
  await listenNativeLayout(event => {
    cachedBrowserSide = event.browserSide === "left" ? "left" : "right";
    nativeBrowserInnerHeight = event.browserInnerHeight;
    if (isBrowserWindow && nativeBrowserInnerHeight > 0) {
      const height = `${Math.round(nativeBrowserInnerHeight)}px`;
      document.documentElement.style.height = height;
      document.body.style.height = height;
      app.style.height = height;
    }
    fileList?.paint();
  });
  if (!isBrowserWindow) {
    settingsState.hints = await desktopHints();
    if (settingsState.hints.wayland) {
      preferences.mode = "single";
      if (settingsState.saved) settingsState.saved.windowMode = "single";
    }
    if (!await ensurePrerequisites()) {
      await quitApp();
      return;
    }
  }
  await listenBrowserAuthStarted(() => { if (browserAuthWaiting > 0) showBrowserAuthNotice(); });
  await listenRemoteAuthenticated(ids => {
    const refresh = ids.includes(browserState.remoteId) && remoteState.needSignIn.has(browserState.remoteId);
    clearRemoteSignIn(ids);
    if (refresh) void refreshFolder();
  });
  await listenRemoteAttention(applyRemoteAttention);
  await listenFolderUpdated(async (remoteId, path) => {
    const refreshed = await listFolder(remoteId, path, true);
    rememberFolder(refreshed);
    if (isShown(remoteId, path)) {
      browserState.snapshot = refreshed; browserState.loading = false; applyBrowserFolderView({ keepFocus: fileListHasFocus(), reveal: false }); scheduleNativeLayout(0);
    }
  });
  if (!isBrowserWindow) await listenRemoteUsageDirty(queueUsageRefresh);
  await listenNativeFileDrop(drop => {
    const { paths, clientX, clientY } = drop;
    if (!paths.length || !browserState.remoteId || !preferences.integratedFileEdits) return;
    void (async () => {
      const target = document.elementFromPoint(clientX, clientY) as HTMLElement | null;
      const targetCard = target?.closest<HTMLElement>(".remote-card");
      const targetRow = target?.closest<HTMLElement>(".file-row[data-entry-directory=true]");
      const cardRemote = remoteById(targetCard?.dataset.remoteId);
      const destinationRemote = cardRemote ? googleCardService(cardRemote).id : browserState.remoteId;
      const destinationPath = targetRow?.dataset.entryPath
        || (targetCard ? rememberedFolderPath(destinationRemote) : browserState.path);
      const remote = remoteById(destinationRemote);
      if (!remote || !await confirmOwned("Upload local items?", `Upload ${paths.length} local item${paths.length === 1 ? "" : "s"} to ${remote.name}${destinationPath ? `/${destinationPath}` : ""}?`, "Upload")) return;
      try {
        await uploadLocalPaths(destinationRemote, destinationPath, paths);
        if (destinationRemote === browserState.remoteId && destinationPath === browserState.path) await refreshFolder();
        else await invalidateFolder(destinationRemote, destinationPath);
      } catch (error) { await showError("Upload files", error); }
    })();
  });
  if (!isBrowserWindow) {
    await listenTrayAnchor(() => scheduleNativeLayout(0));
    await listenTrayCommand(command => {
      if (command === "refresh") void refreshRemoteStatus();
      else if (command === "mount-all") void setAllMounted(true);
      else if (command === "unmount-all") void setAllMounted(false);
      else if (command === "add-remote") void showAddRemote();
      else if (command === "settings") void showAppSettings();
      else if (command === "license") void openLicense();
      else if (command === "about") void showAbout();
      else if (command === "report-bug") void reportBug();
      else if (command === "shortcuts") void showShortcuts();
      else if (command === "export-config") void exportBundle();
      else if (command === "import-config") void importBundle(refreshRemoteStatus);
      else if (command === "sync-all") void synchronizeAllOffline();
      else if (command === "remove-all-offline") void removeOfflineFiles();
      else if (command === "clear-all-cache") void clearCache();
      else if (command === "open-config-backup") void openConfigBackupFolder();
      else if (command.startsWith("remote-action:")) {
        const payload = command.slice("remote-action:".length);
        const separator = payload.indexOf(":");
        const action = payload.slice(0, separator);
        const remote = remoteById(payload.slice(separator + 1));
        if (!remote) return;
        if (action === "select") void selectRemote(remote.id);
        else if (action === "mount") void changeRemoteMount(remote.id);
        else if (action === "folder") void openMountedFolder(remote.id, "");
        else if (action === "web") void openRemoteWeb(remote.id);
        else if (action === "config") void showRemoteConfig(remote);
        else if (action === "reauth") void reauthenticateFromMenu(remote.id);
        else if (action === "sync") void synchronizeOffline(remote.id);
        else if (action === "remove-offline") void removeOfflineFiles(remote.id);
        else if (action === "clear-cache") void (async () => {
          await clearResolvedCache(remote.id);
          if (browserState.remoteId === remote.id) await refreshFolder();
        })();
      }
    });
  }
  if (!isBrowserWindow) {
    await reconcileGoogleRemotes().catch(error => showError("Google setup", error));
  }
  remoteState.all = await listRemotes();
  remoteState.active = browserState.remoteId = remoteState.all[0] ? googleCardService(remoteState.all[0]).id : "";
  if (!isBrowserWindow) await listenGoogleService(id => {
    const service = remoteState.all.find(remote => remote.id === id && remote.googleGroup);
    if (service) void switchGoogleService(service);
  });
  browserState.path = rememberedFolderPath(browserState.remoteId);
  if (isBrowserWindow) {
    const initial = await getBrowserState();
    if (initial) {
      remoteState.active = browserState.remoteId = initial.remoteId;
      browserState.path = initial.path;
    }
    await listenBrowserState(async state => {
      const generation = ++browserState.selectionGeneration;
      const refreshedRemotes = await listRemotes();
      if (generation !== browserState.selectionGeneration) return;
      remoteState.all = refreshedRemotes;
      const focus = Boolean(state.focus);
      await syncBrowserMemory();
      if (generation !== browserState.selectionGeneration) return;
      ++browserState.requestGeneration;
      remoteState.active = state.remoteId;
      showFolder(state.remoteId, state.path || rememberedFolderPath(state.remoteId));
      applyBrowserFolderView({ reveal: true, keepFocus: focus });
      if (searchIsActive("remote")) {
        searchState.remote.loading = true;
        searchState.remote.results = [];
        scheduleSearch("remote");
      }
      scheduleNativeLayout(0);
      await loadSnapshot();
      if (generation !== browserState.selectionGeneration) return;
      applyBrowserFolderView({ reveal: true, keepFocus: focus });
      if (focus) fileList?.focus();
      scheduleNativeLayout(0);
    });
    await listenUiPreferences(state => {
      Object.assign(preferences, state);
      applyPreferences();
      render();
    });
  }
  render();
  if (!isBrowserWindow && !tutorialWasSeen()) queueMicrotask(startRemoteTutorial);
  if (!isBrowserWindow) window.setInterval(() => void renewStoredLicense(), 60_000);
  if (!isBrowserWindow && preferences.mode === "multiple" && !licenseLocked()) {
    await setDetachedBrowser(true);
    await emitBrowserState(browserState.remoteId, browserState.path);
  } else if (!isBrowserWindow && licenseLocked()) {
    void setDetachedBrowser(false);
    void openLicense();
    void layoutNativeWindows().then(() => showStartupWindows());
    return;
  }
  await startRemoteBrowsing();
}

async function startRemoteBrowsing(): Promise<void> {
  if (browsingStarted) return;
  browsingStarted = true;
  if (browserState.remoteId) {
    await loadSnapshot();
    if (preferences.mode === "single" || isBrowserWindow) renderBrowserOnly();
    else await emitBrowserState(browserState.remoteId, browserState.path);
  }
  scheduleFolderPoll();
  if (!isBrowserWindow) {
    for (const remote of remoteState.all) queueUsageRefresh(remote.id);
    window.setTimeout(() => void startInitialMetadataIndex(), 4000);
  }
  if (!isBrowserWindow) {
    await layoutNativeWindows();
    await showStartupWindows();
  }
  if ((isBrowserWindow || preferences.mode === "single") && searchIsActive("remote")) {
    searchState.remote.loading = true;
    scheduleSearch("remote");
  }
  if (!isBrowserWindow) window.setTimeout(async () => {
    try {
      for (const remoteId of await autoMountRemoteIds()) await changeRemoteMount(remoteId);
    } catch (error) {
      console.error("Auto-mount failed", error);
      showToast("Auto-mount could not start. Try Mount all or check the remote list.");
    }
  }, Math.max(0, (settingsState.saved?.autoMountDelay ?? 2) * 1000));
  if (!isBrowserWindow) {
    scheduleNoticeCheck(2500);
  }
  if (!isBrowserWindow) {
    scheduleOfflineScan();
    window.setTimeout(() => void askAboutCrash(), 1200);
  }
  // The first native focus event can arrive while startup is still awaiting
  // configuration and folder data, before the focused row exists. Restore the
  // DOM owner once initialization has produced the final panes as well.
  queueMicrotask(restoreFocusOwner);
}

void start();
