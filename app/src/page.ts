// Draws the page: the list of remotes with its bars, and the file browser beside it.

import { resetZoom, setZoom } from "./appearance.ts";
import { openExternal } from "./backend.ts";
import { selectRemote } from "./browser_navigation.ts";
import { renderBrowserPane } from "./browser_pane.ts";
import { element } from "./dom.ts";
import { syncFocusChrome } from "./focus.ts";
import { actionIcon } from "./icons.ts";
import { licenseLocked, licenseState } from "./license_state.ts";
import { zoomFactor } from "./model.ts";
import { renderRemoteList } from "./remote_list.ts";
import { showAddRemote } from "./remote_settings.ts";
import { remoteState } from "./remote_state.ts";
import { renderSearchResults, searchRow } from "./search.ts";
import { isBrowserWindow, preferences } from "./settings_state.ts";
import { renderToolbar } from "./toolbar.ts";
import { tutorialIsActive } from "./tutorial.ts";

export function render(): void {
  const app = document.querySelector<HTMLElement>("#app")!;
  if (isBrowserWindow) {
    app.replaceChildren(renderBrowserPane());
    app.className = "browser-only";
  } else {
    const shell = element("main", `app-shell mode-${preferences.mode}`);
    shell.append(renderRemotePane());
    if (preferences.mode === "single" && !licenseLocked()) shell.append(renderBrowserPane());
    app.className = "";
    app.replaceChildren(shell);
  }
  syncFocusChrome();
}

function renderRemotePane(): HTMLElement {
  const pane = element("section", "remote-pane");
  const { checking, current } = licenseState;
  if (!checking && current && current.state !== "licensed") {
    const purchase = element("div", "purchase-row");
    const button = element("button", "primary purchase-button", "Buy license");
    button.title = "Open the Mountlet license purchase page.";
    button.addEventListener("click", () => void openExternal("https://mountlet.app/#pricing"));
    purchase.append(button);
    pane.append(purchase);
  }
  pane.append(renderToolbar(), searchRow("global"));
  if (licenseLocked()) pane.append(element("div", "license-lock-banner", checking ? "Checking license…" : current?.summary || "A license is required to continue."));
  const results = element("div", "global-results");
  results.id = "global-results";
  const list = element("div", "remote-list");
  list.id = "remote-list";
  list.setAttribute("aria-label", "Configured remotes");
  list.addEventListener("pointerleave", () => void selectRemote(remoteState.active, true));
  const footer = element("footer", "main-footer");
  footer.id = "main-footer";
  pane.append(results, list, footer);
  // These find their part by its ID, so the pane must be on the page.
  queueMicrotask(() => { renderRemoteList(); renderSearchResults("global"); renderFooter(); });
  return pane;
}

export function renderFooter(): void {
  const footer = document.querySelector<HTMLElement>("#main-footer");
  if (!footer) return;
  const iconButton = (icon: string, title: string, run: () => void) => {
    const button = actionIcon(icon, title);
    button.addEventListener("click", run);
    return button;
  };
  const add = iconButton("＋", "Add remote", () => void showAddRemote());
  add.dataset.tutorial = "add-remote";
  if (tutorialIsActive()) add.classList.add("tutorial-highlight");
  const reset = element("button", "zoom-reset", "Reset");
  reset.addEventListener("click", resetZoom);
  const zoom = element("div", "zoom-controls");
  zoom.append(
    iconButton("−", "Zoom out", () => setZoom(-1)),
    element("span", "zoom-label", `${Math.round(zoomFactor(preferences.zoomStep) * 100)}%`),
    iconButton("＋", "Zoom in", () => setZoom(1)), reset,
  );
  footer.replaceChildren(add, element("span", "build-label", "Local source"), zoom);
}
