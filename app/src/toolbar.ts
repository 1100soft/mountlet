// The menu bar and the buttons at the top of the main window.

import { showAppSettings, showShortcuts } from "./app_settings.ts";
import { openConfigBackupFolder, openConfigFile, quitApp, setWindowPinned } from "./backend.ts";
import { currentConfigSyncStatus, exportBundle, importBundle, pullConfiguration, pushConfiguration } from "./config_bundle.ts";
import { showContextMenu, type ContextAction } from "./context_menu.ts";
import { element, showToast } from "./dom.ts";
import { reportBug, showAbout } from "./help_dialogs.ts";
import { actionIcon } from "./icons.ts";
import { openLicense } from "./license_gate.ts";
import { refreshNoticeIndicator, showNotices } from "./notices.ts";
import { clearCache, removeOfflineFiles, synchronizeAllOffline } from "./offline_files.ts";
import { reverseRemotes, SORT_ORDERS, sortRemotes } from "./remote_list.ts";
import { refreshRemoteStatus, setAllMounted } from "./remote_mount.ts";
import { showAddRemote, startRemoteTutorial } from "./remote_settings.ts";
import { remoteState } from "./remote_state.ts";
import { settingsState } from "./settings_state.ts";

let windowPinned = false;

const separator: ContextAction = { separator: true };

const menus: Record<string, () => ContextAction[]> = {
  App: () => [
    { label: "Update status", run: () => void refreshRemoteStatus() }, separator,
    { label: "Sync cached files now", run: () => void synchronizeAllOffline() },
    { label: "Remove all offline files", run: () => void removeOfflineFiles() },
    { label: "Clear all resolved cache", run: () => void clearCache() }, separator,
    { label: "License", run: () => void openLicense() }, separator,
    { label: "Quit", run: () => void quitApp() },
  ],
  Mount: () => [
    { label: "Mount all", enabled: remoteState.all.length > 0, run: () => void setAllMounted(true) },
    { label: "Unmount all", enabled: remoteState.all.length > 0, run: () => void setAllMounted(false) }, separator,
    { label: "Add remote", run: () => void showAddRemote() },
  ],
  Config: () => [
    { label: "Export config bundle", run: () => void exportBundle() },
    { label: "Import config bundle", run: () => void importBundle(refreshRemoteStatus) },
    { label: "Open config backup folder", run: () => void openConfigBackupFolder() }, separator,
    { label: "Set config sync location", run: () => void showAppSettings("Config Sync") },
    { label: "Push config to sync location", run: () => void pushConfiguration() },
    { label: "Pull config from sync location", run: () => void pullConfiguration(refreshRemoteStatus) }, separator,
    { label: "Open rclone config file", run: () => void openConfigFile("rclone") },
    { label: "Open App config file", run: () => void openConfigFile("app") },
    { label: "Open Mounts config file", run: () => void openConfigFile("mounts") },
  ],
  Help: () => [
    { label: "Add a remote tutorial", run: startRemoteTutorial },
    { label: "Keyboard shortcuts", run: () => void showShortcuts() }, separator,
    { label: "Report bug", run: () => reportBug() },
    { label: "About Mountlet", run: () => void showAbout() },
  ],
};

export function renderToolbar(): HTMLElement {
  const menuBar = element("nav", "menu-bar");
  for (const [label, actions] of Object.entries(menus)) {
    const button = element("button", "menu-button", label);
    button.type = "button";
    button.addEventListener("click", event => showContextMenu(event, actions()));
    menuBar.append(button);
  }
  const toolbar = element("div", "toolbar");
  const add = (icon: string, title: string, run: (event: MouseEvent) => void) => {
    const button = actionIcon(icon, title);
    button.addEventListener("click", run);
    toolbar.append(button);
    return button;
  };
  add("⚙", "App configuration", () => void showAppSettings());
  const push = add("⇧", "Push configuration", () => void pushConfiguration());
  const pull = add("⇩", "Pull configuration", () => void pullConfiguration(refreshRemoteStatus));
  if (settingsState.saved?.configSyncRemote) void currentConfigSyncStatus().then(status => {
    push.classList.toggle("sync-dirty", status.localChanged);
    push.title = status.localChanged ? "Push configuration (local config changed)" : "Push configuration";
    pull.classList.toggle("sync-dirty", status.remoteChanged);
    pull.title = status.remoteChanged ? "Pull configuration (synced config changed)" : "Pull configuration";
  });
  add("↻", "Sync all cached files", () => void synchronizeAllOffline());
  add("⇊", "Remove all offline copies", () => void removeOfflineFiles());
  add("⌫", "Clear all cached files", () => void clearCache());
  add("⇅", "Sort remotes", showSortMenu);
  add("♧", "Notifications", () => void showNotices()).classList.add("notification-button");
  const pin = add("⌖", "Keep window visible", () => {
    windowPinned = !windowPinned;
    pin.classList.toggle("active", windowPinned);
    void setWindowPinned(windowPinned);
  });
  pin.classList.toggle("active", windowPinned);
  if (settingsState.hints && !settingsState.hints.pinSupported) {
    pin.disabled = true;
    pin.title = "GNOME on Wayland does not allow apps to pin their own windows.";
  }
  // The mark is on the button, so the button must be on the page.
  queueMicrotask(() => void refreshNoticeIndicator());
  const header = element("header", "app-header");
  header.append(menuBar, toolbar);
  return header;
}

function showSortMenu(event: MouseEvent): void {
  showContextMenu(event, [
    ...SORT_ORDERS.map(([order, label]) => ({
      label,
      run: () => { if (!sortRemotes(order)) showToast("Storage usage is loading. Try again when the values appear."); },
    })),
    { label: "Reverse order", run: reverseRemotes },
  ]);
}
