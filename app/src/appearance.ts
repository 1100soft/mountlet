// Theme and zoom: changing, applying and saving them.

import { emitUiPreferences, loadAppSettings, saveAppSettings } from "./backend.ts";
import { fileList } from "./browser_pane.ts";
import { applyMetricVariables } from "./geometry.ts";
import { refreshTintedIcons } from "./icons.ts";
import { MAX_ZOOM_STEP, MIN_ZOOM_STEP, zoomFactor } from "./model.ts";
import { render, renderFooter } from "./page.ts";
import { isBrowserWindow, preferences, settingsState } from "./settings_state.ts";
import { scheduleNativeLayout } from "./window_size.ts";

let zoomTimer = 0;
let saveTimer = 0;

/** Also keeps mode, theme and zoom for the first picture of the next start. */
export function applyPreferences(): void {
  const root = document.documentElement;
  root.dataset.theme = preferences.theme;
  root.style.colorScheme = preferences.theme === "system" ? "light dark" : preferences.theme;
  root.style.setProperty("--zoom", String(zoomFactor(preferences.zoomStep)));
  applyMetricVariables(preferences.zoomStep);
  refreshTintedIcons();
  localStorage.setItem("mountlet-mode", preferences.mode);
  localStorage.setItem("mountlet-theme", preferences.theme);
  localStorage.setItem("mountlet-zoom", String(preferences.zoomStep));
}

function saveSoon(): void {
  if (isBrowserWindow) return;
  window.clearTimeout(saveTimer);
  saveTimer = window.setTimeout(async () => {
    // The settings dialog saves all settings itself, and would bring back the old ones.
    if (document.querySelector(".modal-layer")) { saveSoon(); return; }
    try {
      const { mode, theme, zoomStep, integratedFileEdits, fileListMaxItems } = preferences;
      const current = settingsState.saved ?? await loadAppSettings();
      settingsState.saved = await saveAppSettings({ ...current, windowMode: mode, theme, zoomSteps: zoomStep, integratedFileEdits, fileListMaxItems });
    } catch { /* The next change of zoom, theme or settings saves again. */ }
  }, 200);
}

function saveAndShare(): void {
  saveSoon();
  if (!isBrowserWindow) void emitUiPreferences(preferences);
}

export function cycleTheme(): void {
  preferences.theme = preferences.theme === "system" ? "light" : preferences.theme === "light" ? "dark" : "system";
  applyPreferences();
  render();
  saveAndShare();
}

function zoomTo(step: number): void {
  preferences.zoomStep = Math.min(MAX_ZOOM_STEP, Math.max(MIN_ZOOM_STEP, step));
  renderFooter();
  window.clearTimeout(zoomTimer);
  zoomTimer = window.setTimeout(() => {
    applyPreferences();
    fileList?.paint();
    scheduleNativeLayout(0);
    saveAndShare();
  }, 80);
}

export const setZoom = (delta: number): void => zoomTo(preferences.zoomStep + delta);
export const resetZoom = (): void => zoomTo(0);
