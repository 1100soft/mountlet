// The panel that covers the files of a remote until the user has signed in to it.

import { openExternal, openRemoteWeb } from "./backend.ts";
import { refreshFolder } from "./browser_navigation.ts";
import { browserState } from "./browser_state.ts";
import { element } from "./dom.ts";
import { showRemoteConfig, signInToRemote } from "./main.ts";
import { OAUTH_REMOTE_TYPES } from "./remote_auth.ts";
import { remoteById, remoteState } from "./remote_state.ts";

/** Adds, changes or removes the panel. An unchanged panel stays, so that it keeps the focus. */
export function updateBrowserSignIn(pane: Element): void {
  const remoteId = browserState.remoteId;
  const existing = pane.querySelector<HTMLElement>(".browser-sign-in-layer");
  if (!remoteState.needSignIn.has(remoteId)) {
    existing?.remove();
    for (const child of pane.children) if (child instanceof HTMLElement) child.inert = false;
    return;
  }
  const failure = remoteState.signInFailures.get(remoteId);
  if (existing?.dataset.remoteId === remoteId) {
    const message = existing.querySelector<HTMLElement>(".browser-sign-in-error");
    if (message && message.textContent !== (failure ?? "")) {
      message.textContent = failure ?? "";
      message.hidden = !failure;
    }
    const help = existing.querySelector<HTMLElement>(".browser-sign-in-help");
    if (help) help.hidden = !failure;
    return;
  }
  existing?.remove();

  const remote = remoteById(remoteId);
  const canSignIn = remote && (OAUTH_REMOTE_TYPES.has(remote.provider) || remote.provider === "iclouddrive");
  const layer = element("div", "browser-sign-in-layer");
  layer.dataset.remoteId = remoteId;
  const dialog = element("section", "modal-dialog browser-sign-in-dialog");
  dialog.setAttribute("role", "dialog");
  dialog.setAttribute("aria-label", "Sign-in required");
  dialog.append(element("h2", "", "Sign-in required"));
  dialog.append(element("p", "", `Sign in to ${remote?.providerLabel ?? "this remote"} to browse your files.`));
  const message = element("p", "browser-sign-in-error", failure ?? "");
  message.setAttribute("role", "status");
  message.hidden = !failure;
  dialog.append(message);
  if (remote?.provider === "iclouddrive") {
    const help = element("p", "browser-sign-in-help");
    help.hidden = !failure;
    const link = element("button", "inline-link", "iCloud troubleshooting");
    link.type = "button";
    link.addEventListener("click", () => void openExternal("https://mountlet.app/?faq=icloud-authentication#faq"));
    help.append("If web sign-in fails, try another browser. ", link);
    dialog.append(help);
  }
  const actions = element("div", "dialog-actions");
  if (remote?.provider === "iclouddrive") {
    const web = element("button", "", "Open iCloud");
    web.type = "button";
    web.addEventListener("click", () => void openRemoteWeb(remoteId));
    actions.append(web);
  }
  const button = element("button", "primary", canSignIn ? "Sign in" : "Settings");
  button.type = "button";
  button.addEventListener("click", () => void (async () => {
    button.disabled = true;
    try {
      if (!canSignIn) { if (remote) await showRemoteConfig(remote); return; }
      if (await signInToRemote(remoteId) && browserState.remoteId === remoteId) await refreshFolder();
    } finally {
      button.disabled = false;
      if (layer.isConnected && !document.querySelector(".modal-layer")) button.focus();
    }
  })());
  actions.append(button);
  dialog.append(actions);
  layer.append(dialog);
  const browserHadFocus = pane.contains(document.activeElement);
  for (const child of pane.children) {
    if (child instanceof HTMLElement && !child.classList.contains("browser-title")) child.inert = true;
  }
  pane.append(layer);
  if (browserHadFocus) button.focus();
}
