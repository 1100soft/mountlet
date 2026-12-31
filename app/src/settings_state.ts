// The settings that apply now, and which of the two windows this page is.

import type { DesktopHints } from "./backend.ts";
import type { AppSettings, Preferences } from "./model.ts";
import { matchesShortcut } from "./shortcuts.ts";

/** In two-window mode, the same page runs a second time as the file browser. */
export const isBrowserWindow = new URLSearchParams(location.search).has("browser");

/** Known before the settings are loaded, so that the first picture is right. */
export const preferences: Preferences = {
  mode: (localStorage.getItem("mountlet-mode") as Preferences["mode"]) || "single",
  theme: (localStorage.getItem("mountlet-theme") as Preferences["theme"]) || "system",
  zoomStep: Number(localStorage.getItem("mountlet-zoom") || 0),
  integratedFileEdits: false,
  fileListMaxItems: 0,
};

export const settingsState = {
  /** All of `config.toml`, as last loaded or saved. */
  saved: null as AppSettings | null,
  /** Keys by action. */
  shortcuts: {} as Record<string, string[]>,
  hints: null as DesktopHints | null,
};

/** Whether the user has assigned this key to the action. */
export function isShortcut(event: KeyboardEvent, action: string): boolean {
  return matchesShortcut(event, action, settingsState.shortcuts);
}
