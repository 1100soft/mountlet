// The license as the app knows it now.

import type { LicenseStatus } from "./backend.ts";

export const licenseState = {
  current: null as LicenseStatus | null,
  /** The saved license is being renewed at startup, so it is not missing. */
  checking: false,
  /** Counts changes of the license. A late reply must not replace a newer one. */
  revision: 0,
};

/** Without a valid license, the remotes and the browser are not available. */
export function licenseLocked(): boolean {
  return licenseState.checking || licenseState.current?.state === "expired";
}

export function setLicense(status: LicenseStatus | null): void {
  const { current } = licenseState;
  if (current?.state !== status?.state || current?.licenseKey !== status?.licenseKey) licenseState.revision += 1;
  licenseState.current = status;
}
