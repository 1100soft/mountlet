// Keys and the mouse wheel for the whole page. The file list and the search fields handle
// their own keys first, and a dialog keeps all keys to itself.

import { cycleTheme, resetZoom, setZoom } from "./appearance.ts";
import { openRemoteWeb } from "./backend.ts";
import { fileList } from "./browser_pane.ts";
import { focusBrowserList, focusRemoteList, focusSearchField } from "./focus.ts";
import { activeCard, moveSelectedRemote, selectAdjacentRemote } from "./remote_list.ts";
import { changeRemoteMount } from "./remote_mount.ts";
import { showRemoteConfig } from "./remote_settings.ts";
import { remoteById, remoteState } from "./remote_state.ts";
import { moveSearchSelection } from "./search.ts";
import { searchHasResults } from "./search_state.ts";
import { isBrowserWindow, isShortcut } from "./settings_state.ts";
import { browserSide } from "./window_size.ts";

/** The arrow keys point to a pane on the screen, and the browser can be on either side. */
export const pointsToBrowser = (key: string): boolean => key === (browserSide() === "left" ? "ArrowLeft" : "ArrowRight");
export const pointsToRemotes = (key: string): boolean => key === (browserSide() === "left" ? "ArrowRight" : "ArrowLeft");

/** Opens the menu of the selected file or remote as if by a click on it. */
function openMenuByKey(inBrowser: boolean): boolean {
  const target = inBrowser
    ? document.querySelector<HTMLElement>(`.file-row[data-index="${fileList?.currentIndex() ?? -1}"]`) ?? document.querySelector<HTMLElement>(".file-viewport")
    : activeCard();
  if (!target) return false;
  const box = target.getBoundingClientRect();
  target.dispatchEvent(new MouseEvent("contextmenu", {
    bubbles: true, cancelable: true,
    clientX: box.left + Math.min(24, box.width / 2), clientY: box.top + Math.min(24, box.height / 2),
  }));
  return true;
}

/** Returns whether the key was for the remotes. */
function handleRemoteKey(event: KeyboardEvent, inResults: boolean): boolean {
  const on = (action: string) => isShortcut(event, action);
  const remoteId = remoteState.active;
  if (on("common_next")) selectAdjacentRemote(1);
  else if (on("common_previous")) selectAdjacentRemote(-1);
  else if ((event.shiftKey && event.key === "ArrowDown") || on("remote_move_down")) moveSelectedRemote(1);
  else if ((event.shiftKey && event.key === "ArrowUp") || on("remote_move_up")) moveSelectedRemote(-1);
  else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
    const delta = event.key === "ArrowDown" ? 1 : -1;
    if (inResults && searchHasResults("global")) moveSearchSelection("global", delta);
    else selectAdjacentRemote(delta);
  }
  else if (on("common_search") && focusSearchField("global")) { /* The field has the focus now. */ }
  else if (on("remote_switch_pane")) { if (pointsToBrowser(event.key)) focusBrowserList(); }
  else if (on("remote_enter_browser")) focusBrowserList();
  else if (on("remote_toggle_mount")) { if (remoteId) void changeRemoteMount(remoteId); }
  else if (on("remote_config")) { const remote = remoteById(remoteId); if (remote) void showRemoteConfig(remote); }
  else if (on("remote_open_browser")) { if (remoteId) void openRemoteWeb(remoteId); }
  else return false;
  return true;
}

/** Returns whether the key was for the file browser. The file list has its own keys. */
function handleBrowserKey(event: KeyboardEvent, inResults: boolean): boolean {
  const on = (action: string) => isShortcut(event, action);
  if (inResults && (event.key === "ArrowDown" || event.key === "ArrowUp")) moveSearchSelection("remote", event.key === "ArrowDown" ? 1 : -1);
  else if (on("common_search") && focusSearchField("remote")) { /* The field has the focus now. */ }
  else if (on("browser_switch_pane")) { if (pointsToRemotes(event.key)) focusRemoteList(); }
  else return false;
  return true;
}

function handleKey(event: KeyboardEvent): boolean {
  const target = event.target as HTMLElement | null;
  const inBrowser = isBrowserWindow || Boolean(target?.closest("#browser-pane"));
  if (!target?.matches("input, textarea, [contenteditable=true]")) {
    if (isShortcut(event, "common_context_menu") && openMenuByKey(inBrowser)) return true;
    if (inBrowser ? handleBrowserKey(event, Boolean(target?.closest("#remote-search-results"))) : handleRemoteKey(event, Boolean(target?.closest("#global-results")))) return true;
  }
  if (isShortcut(event, "common_zoom_in")) setZoom(1);
  else if (isShortcut(event, "common_zoom_out")) setZoom(-1);
  else if (isShortcut(event, "common_zoom_reset")) resetZoom();
  else if (isShortcut(event, "common_cycle_theme")) cycleTheme();
  else return false;
  return true;
}

document.addEventListener("keydown", event => {
  if (event.defaultPrevented || document.querySelector(".modal-layer")) return;
  if (handleKey(event)) event.preventDefault();
});

document.addEventListener("wheel", event => {
  if (!event.ctrlKey) return;
  setZoom(event.deltaY < 0 ? 1 : -1);
  event.preventDefault();
}, { passive: false });
