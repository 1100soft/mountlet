// What the state of the license does to the app: locking it, renewing the license, and
// starting the work again afterwards.

import { emitBrowserState, licenseStatus, refreshLicense, setDetachedBrowser, type LicenseStatus } from "./backend.ts";
import { scheduleFolderPoll, stopFolderPoll } from "./browser_navigation.ts";
import { browserState } from "./browser_state.ts";
import { bounded } from "./dom.ts";
import { showLicense } from "./license_dialog.ts";
import { resolveStartupLicense } from "./license_startup.ts";
import { licenseState, setLicense } from "./license_state.ts";
import { render } from "./page.ts";
import { isBrowserWindow, preferences } from "./settings_state.ts";
import { startRemoteBrowsing } from "./startup.ts";
import { scheduleNativeLayout } from "./window_size.ts";

let startupRenewal: Promise<LicenseStatus | null> | null = null;
let renewing = false;

function applyLicense(status: LicenseStatus | null): void {
  setLicense(status);
  render();
  scheduleNativeLayout(0);
}

/** Starts at once, so that the renewal runs while the settings are loaded. */
export function requestStartupLicense(): Promise<LicenseStatus | null> {
  const request = licenseStatus();
  startupRenewal = request.then(status => resolveStartupLicense(status, refreshLicense)).catch(() => null);
  return bounded(request, 15000, "License status timed out.").catch(() => null);
}

/** An expired license that has a key counts as being checked, not missing, until the renewal ends. */
export async function applyStartupLicense(status: LicenseStatus | null): Promise<void> {
  licenseState.current = status;
  if (status?.state !== "expired" || !status.licenseKey) return;
  licenseState.checking = true;
  applyLicense(status);
  const renewed = await startupRenewal;
  licenseState.checking = false;
  applyLicense(renewed);
}

async function resumeLicensedUi(): Promise<void> {
  if (!isBrowserWindow && preferences.mode === "multiple") {
    await setDetachedBrowser(true);
    if (browserState.remoteId) await emitBrowserState(browserState.remoteId, browserState.path);
  }
  await startRemoteBrowsing();
  scheduleFolderPoll();
}

/** For the license that expires while the app runs. Runs once a minute. */
export async function renewStoredLicense(): Promise<void> {
  if (isBrowserWindow || renewing) return;
  renewing = true;
  const keyField = () => document.querySelector<HTMLInputElement>(".license-key-controls input");
  try {
    const local = await licenseStatus();
    if (local.state !== "expired" || !local.licenseKey || local.licenseKey !== licenseState.current?.licenseKey) return;
    const key = local.licenseKey;
    applyLicense(local);
    stopFolderPoll();
    const field = keyField();
    const revision = licenseState.revision;
    const renewed = await refreshLicense();
    // The user may have activated another key or deactivated this one meanwhile.
    if (licenseState.revision !== revision || licenseState.current?.licenseKey !== key || licenseState.current.state === "licensed") return;
    applyLicense(renewed);
    if (renewed.state === "licensed") await resumeLicensedUi();
    if (document.querySelector(".license-dialog") && (!field || field.value.trim() === key)) void openLicense();
  } catch {
    // The app stays locked and keeps the key, so that the next minute can try again.
    const field = keyField();
    if (field && field.value.trim() === licenseState.current?.licenseKey && !document.activeElement?.closest(".license-form")) void openLicense();
  } finally { renewing = false; }
}

export async function openLicense(): Promise<void> {
  if (licenseState.checking) await startupRenewal;
  await showLicense({
    apply: applyLicense,
    async activated() {
      await resumeLicensedUi();
      scheduleNativeLayout(0);
    },
    async deactivated(status) {
      setLicense(status);
      await setDetachedBrowser(false);
      render();
      scheduleNativeLayout(0);
    },
  });
}
