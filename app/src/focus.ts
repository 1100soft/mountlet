// Which part of the page has the keyboard focus, and giving it back.
//
// The focus gets lost when a dialog or menu closes, when a part of the page is drawn
// anew, and when the window is hidden. The part that had it last gets it again.

import { focusNativeWindow, invalidateFolder, listFolder } from "./backend.ts";
import { fileList } from "./browser_pane.ts";
import { browserState } from "./browser_state.ts";
import { suppressRemoteHover } from "./remote_hover.ts";
import { activeCard } from "./remote_list.ts";
import { startRemoteTutorial } from "./remote_settings.ts";
import type { SearchScope } from "./search_state.ts";
import { isBrowserWindow, preferences } from "./settings_state.ts";
import { tutorialIsActive } from "./tutorial.ts";

type FocusOwner = "main" | "browser" | "global-search" | "remote-search";

let owner: FocusOwner = "main";
/** The owner when the window lost the focus. Focus events until it returns do not count. */
let ownerBeforeBlur: FocusOwner | null = null;

const dialogIsOpen = () => Boolean(document.querySelector(".modal-layer"));

export function fileListHasFocus(): boolean {
  return Boolean(document.activeElement?.closest("#browser-pane .file-viewport"));
}

/** Marks the pane that the keys go to. */
export function syncFocusChrome(): void {
  const inBrowser = isBrowserWindow || owner === "browser" || owner === "remote-search";
  const pane = !document.hasFocus() ? "none" : inBrowser ? "browser" : "main";
  document.documentElement.dataset.focusOwner = pane;
  document.querySelector(".remote-pane")?.classList.toggle("focus-active", pane === "main");
  document.querySelector(".browser-pane")?.classList.toggle("focus-active", pane === "browser");
}

function rememberOwner(target: EventTarget | null): void {
  const active = target instanceof HTMLElement ? target : null;
  // A dialog or menu gives the focus back to the part that had it before.
  if (active?.closest(".modal-layer, .context-menu")) return;
  if (active?.closest(".browser-pane .search-input")) owner = "remote-search";
  else if (active?.closest(".remote-pane .search-input")) owner = "global-search";
  else if (active?.closest("#browser-pane")) owner = "browser";
  else owner = "main";
  syncFocusChrome();
}

/** Returns false if there is no such field, or if it has the focus already. */
export function focusSearchField(scope: SearchScope): boolean {
  const field = document.querySelector<HTMLInputElement>(scope === "remote" ? ".browser-pane .search-input" : ".remote-pane .search-input");
  if (!field || document.activeElement === field) return false;
  field.focus();
  field.select();
  rememberOwner(field);
  return true;
}

export function focusRemoteList(): void {
  if (isBrowserWindow) { void focusNativeWindow("main"); return; }
  suppressRemoteHover();
  activeCard()?.focus({ preventScroll: true });
}

export function focusBrowserList(): void {
  suppressRemoteHover();
  if (preferences.mode === "multiple" && !isBrowserWindow) void focusNativeWindow("browser");
  else fileList?.focus();
}

export function restoreFocusOwner(): void {
  const dialog = document.querySelector<HTMLElement>(".modal-layer .modal-dialog");
  if (dialog) {
    (dialog.querySelector<HTMLElement>("button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled)") ?? dialog).focus({ preventScroll: true });
    return;
  }
  owner = ownerBeforeBlur ?? owner;
  ownerBeforeBlur = null;
  if (owner === "remote-search") focusSearchField("remote");
  else if (owner === "global-search") focusSearchField("global");
  else if (isBrowserWindow || owner === "browser") fileList?.focus();
  else focusRemoteList();
}

/** For after something that had the focus was removed. */
export function restoreLostFocus(): void {
  if (!dialogIsOpen() && document.activeElement === document.body) restoreFocusOwner();
}

/** The native side has given this window the focus. With `toRemotes`, the remote list gets it. */
export function windowGotFocus(toRemotes: boolean): void {
  if (toRemotes && !isBrowserWindow) owner = ownerBeforeBlur = "main";
  restoreFocusOwner();
  syncFocusChrome();
}

document.addEventListener("focusin", event => rememberOwner(event.target));
document.addEventListener("mountlet-modal-change", restoreLostFocus);

document.addEventListener("visibilitychange", () => {
  if (document.hidden) return;
  if (tutorialIsActive() && !dialogIsOpen()) startRemoteTutorial();
  else restoreFocusOwner();
});

window.addEventListener("blur", () => {
  ownerBeforeBlur = owner;
  syncFocusChrome();
});

let folderCheckTimer = 0;
window.addEventListener("focus", () => {
  syncFocusChrome();
  if (dialogIsOpen()) return;
  // The user may have changed files elsewhere. A change arrives as a native event.
  window.clearTimeout(folderCheckTimer);
  folderCheckTimer = window.setTimeout(() => {
    const { remoteId, path, loading } = browserState;
    if (!remoteId || loading || !document.querySelector("#browser-pane")) return;
    void invalidateFolder(remoteId, path).then(() => listFolder(remoteId, path)).catch(() => undefined);
  }, 250);
  restoreFocusOwner();
});

// A click on these buttons leaves the focus where it is.
document.addEventListener("mousedown", event => {
  if (isBrowserWindow) return;
  if ((event.target as HTMLElement | null)?.closest(".icon-button, .source-button, .menu-button, .zoom-label")) event.preventDefault();
});
