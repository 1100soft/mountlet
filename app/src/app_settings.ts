// Opening the settings and shortcuts, and applying what the user has saved.

import { applyPreferences } from "./appearance.ts";
import { emitBrowserState, emitUiPreferences, listFileManagers, loadAppSettings, saveAppSettings, setDetachedBrowser } from "./backend.ts";
import { browserState } from "./browser_state.ts";
import type { AppSettings } from "./model.ts";
import { render } from "./page.ts";
import { remoteState } from "./remote_state.ts";
import { openAppSettingsDialog } from "./settings_dialog.ts";
import { preferences, settingsState } from "./settings_state.ts";
import { resolveShortcutSettings } from "./shortcuts.ts";
import { openShortcutDialog } from "./shortcuts_dialog.ts";
import { scheduleNativeLayout } from "./window_size.ts";

async function save(next: AppSettings): Promise<AppSettings> {
  const saved = settingsState.saved = await saveAppSettings(next);
  settingsState.shortcuts = resolveShortcutSettings(saved.shortcuts);
  return saved;
}

export async function showShortcuts(): Promise<void> {
  openShortcutDialog(await loadAppSettings(), async next => { await save(next); });
}

export async function showAppSettings(initialPage?: string): Promise<void> {
  const settings = settingsState.saved = await loadAppSettings();
  const fileManagers = await listFileManagers().catch(() => []);
  openAppSettingsDialog({ ...settings, zoomSteps: preferences.zoomStep }, remoteState.all, async next => {
    const previousMode = preferences.mode;
    const saved = await save(next);
    preferences.mode = saved.windowMode;
    preferences.theme = saved.theme;
    preferences.zoomStep = saved.zoomSteps;
    preferences.integratedFileEdits = saved.integratedFileEdits;
    preferences.fileListMaxItems = saved.fileListMaxItems;
    applyPreferences();
    if (previousMode !== preferences.mode) await setDetachedBrowser(preferences.mode === "multiple");
    render();
    if (preferences.mode === "multiple" && browserState.remoteId) await emitBrowserState(browserState.remoteId, browserState.path);
    await emitUiPreferences(preferences);
    scheduleNativeLayout(0);
  }, { fileManagers, wayland: Boolean(settingsState.hints?.wayland), initialPage });
}
