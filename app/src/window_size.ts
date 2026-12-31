// The size of the windows. The native side decides it; this file measures the page for it
// and passes on what it decided.

import { applyWindowLayout } from "./backend.ts";
import { fileList } from "./browser_pane.ts";
import { browserState } from "./browser_state.ts";
import { metricsAt, scaledMetric } from "./geometry.ts";
import { licenseLocked, licenseState } from "./license_state.ts";
import { isOnCard, visibleRemotes } from "./remote_state.ts";
import { searchIsActive } from "./search_state.ts";
import { isBrowserWindow, preferences } from "./settings_state.ts";

let layoutTimer = 0;
let dialogMinHeight = 0;
let side: "left" | "right" = "right";
let browserInnerHeight = 0;

/** Where the file browser is, seen from the list of remotes. */
export const browserSide = (): "left" | "right" => side;

/** The search results show up to six rows. Their margin differs between the two searches. */
function searchHeight(scope: "global" | "remote"): number {
  if (!searchIsActive(scope)) return 0;
  const metrics = metricsAt(preferences.zoomStep);
  return metrics.searchHeader + 6 * metrics.searchRow + scaledMetric(scope === "global" ? 4 : 5, preferences.zoomStep);
}

/** The height that the rows of the file list can use. */
export function fileViewportBudget(): number {
  const chrome = metricsAt(preferences.zoomStep).browserChrome + searchHeight("remote");
  // The page can still have its old size when the native side has already set a new one.
  return Math.max(window.innerHeight - chrome, browserInnerHeight > 0 ? browserInnerHeight - chrome : 0, 0);
}

/** What is above and below the cards. */
function remoteChrome(): { remoteCardTop: number; remoteChromeHeight: number; globalSearchHeight: number } {
  const pane = document.querySelector<HTMLElement>(".remote-pane")?.getBoundingClientRect();
  const list = document.querySelector<HTMLElement>(".remote-list");
  if (!pane || !list) {
    const metrics = metricsAt(preferences.zoomStep);
    const globalSearchHeight = searchHeight("global");
    const above = globalSearchHeight + (licenseState.current && licenseState.current.state !== "licensed" ? metrics.purchaseRow : 0);
    return { remoteCardTop: metrics.remoteCardTop + above, remoteChromeHeight: metrics.remoteChrome + above, globalSearchHeight };
  }
  // Measured, because gaps can be fractional at another zoom. A sum of rounded metrics
  // would be off.
  const box = list.getBoundingClientRect();
  const style = getComputedStyle(list);
  const top = box.top - pane.top + (Number.parseFloat(style.borderTopWidth) || 0);
  const bottom = pane.bottom - box.bottom + (Number.parseFloat(style.borderBottomWidth) || 0);
  // The results of the search are part of what was measured.
  return { remoteCardTop: Math.ceil(top), remoteChromeHeight: Math.ceil(top + bottom), globalSearchHeight: 0 };
}

export async function layoutNativeWindows(): Promise<void> {
  const metrics = metricsAt(preferences.zoomStep);
  const remotes = visibleRemotes();
  const items = browserState.snapshot?.entries.length ?? 0;
  const desktop = window.screen as Screen & { availLeft?: number; availTop?: number };
  await applyWindowLayout({
    mode: licenseLocked() ? "single" : preferences.mode,
    // The detached browser follows the displayed remote, including previews.
    selectedIndex: Math.max(0, remotes.findIndex(remote => isOnCard(remote, browserState.remoteId))),
    remoteCount: remotes.length,
    browserItems: preferences.fileListMaxItems > 0 ? Math.min(items, preferences.fileListMaxItems) : items,
    ...remoteChrome(),
    browserSearchHeight: searchHeight("remote"),
    remoteRowHeight: metrics.remoteRow,
    remoteListMinHeight: scaledMetric(180, preferences.zoomStep),
    remotePaneWidth: metrics.remotePaneWidth,
    singleWindowWidth: metrics.singleWindowWidth,
    browserChromeHeight: metrics.browserChrome,
    browserRowHeight: metrics.fileRow,
    browserWidth: metrics.browserWidth,
    browserMinHeight: preferences.mode === "single" ? scaledMetric(340, preferences.zoomStep) : metrics.browserMinHeight,
    dialogMinHeight,
    availableX: desktop.availLeft ?? 0,
    availableY: desktop.availTop ?? 0,
    availableWidth: desktop.availWidth,
    availableHeight: desktop.availHeight,
  });
}

export function scheduleNativeLayout(delay = 70): void {
  window.clearTimeout(layoutTimer);
  layoutTimer = window.setTimeout(() => void layoutNativeWindows(), delay);
}

/** The native side has placed the windows. */
export function nativeLayoutChanged(layout: { browserSide: string; browserInnerHeight: number }): void {
  side = layout.browserSide === "left" ? "left" : "right";
  browserInnerHeight = layout.browserInnerHeight;
  if (isBrowserWindow && browserInnerHeight > 0) {
    const height = `${Math.round(browserInnerHeight)}px`;
    for (const part of [document.documentElement, document.body, document.querySelector<HTMLElement>("#app")!]) part.style.height = height;
  }
  fileList?.paint();
}

// The window must be high enough for the open dialog.
document.addEventListener("mountlet-modal-change", () => {
  if (isBrowserWindow) return;
  requestAnimationFrame(() => {
    const dialog = document.querySelector<HTMLElement>(".modal-layer .modal-dialog");
    const layer = dialog?.closest<HTMLElement>(".modal-layer");
    const height = dialog && layer ? Math.ceil(dialog.scrollHeight + 2 * (Number.parseFloat(getComputedStyle(layer).paddingTop) || 0)) : 0;
    if (height === dialogMinHeight) return;
    dialogMinHeight = height;
    scheduleNativeLayout(0);
  });
});
