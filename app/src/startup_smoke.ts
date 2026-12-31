// The page's part of the startup check of the packages (`startup_smoke.rs`). It uses the real
// page and native side, with made-up remotes, and needs no cloud account.

import { openAddRemoteDialog } from "./add_remote_dialog.ts";
import { appVersion, bugReportPreview, checkPrerequisites, completeStartupSmoke, desktopHints, getBrowserState, licenseStatus, listRemotes, loadAppSettings, loadPreferences, loadShortcuts, oauthClientAvailability, refreshNativeTrayMenu, showStartupWindows } from "./backend.ts";
import { persistBrowserPath, rememberedFolderPath } from "./browser_memory.ts";
import { currentSelection, selectRemote, stopFolderPoll } from "./browser_navigation.ts";
import { browserState, showNoRemote } from "./browser_state.ts";
import { bounded, element } from "./dom.ts";
import type { Preferences } from "./model.ts";
import { render } from "./page.ts";
import { defaultOAuthClient } from "./remote_auth.ts";
import { checkRemoteSettingsForm } from "./remote_dialog_smoke.ts";
import { armRemoteHover } from "./remote_hover.ts";
import { switchService } from "./remote_mount.ts";
import { remoteState } from "./remote_state.ts";
import { preferences } from "./settings_state.ts";

/** Ends the app, also after a failure. */
export async function runStartupSmoke(): Promise<void> {
  const checks: string[] = [];
  const failure = await runChecks(checks).then(() => null, error => error instanceof Error ? error.message : JSON.stringify(error));
  await completeStartupSmoke(checks, failure);
}

async function runChecks(checks: string[]): Promise<void> {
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
  await checkAddRemoteForm(); checks.push("add-remote-fields");
  const app = document.querySelector<HTMLElement>("#app")!;
  app.replaceChildren(element("main", "startup-smoke", "Mountlet startup ready"));
  if (app.querySelector<HTMLElement>(".startup-smoke")?.textContent !== "Mountlet startup ready") {
    throw new Error("The production frontend did not render its startup probe");
  }
  checks.push("frontend-render");
}

async function checkAddRemoteForm(): Promise<void> {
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
}

/** Uses the real events of the cards, and previews that end before they have loaded. */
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
  await switchService(remoteState.all[1]);
  if (browserState.remoteId !== b || browserState.path !== `folder-${b}`) throw new Error("Photos did not restore its own location");
  if (mode === "multiple" && (await getBrowserState())?.remoteId !== b) throw new Error("Detached browser did not switch Google services");
  await switchService(remoteState.all[0]);
  if (browserState.remoteId !== a || browserState.path !== `folder-${a}`) throw new Error("Drive did not restore its own location");
  localStorage.removeItem("mountlet-google-service:smoke-google");
  stopFolderPoll();
  remoteState.all = [];
  showNoRemote();
}
