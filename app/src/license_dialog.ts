// The License dialog: the key, activation, and the devices that use the license.

import { activateLicense, clipboardText, deactivateLicenseDevice, licenseDefaultDeviceLabel, licenseDevices, licenseStatus, openExternal, type LicenseStatus } from "./backend.ts";
import { closeOpenDialog, confirmOwned, createDialog, showError } from "./dialogs.ts";
import { bounded, element, showToast } from "./dom.ts";
import { actionIcon } from "./icons.ts";
import { bindLicenseKeyPaste } from "./license_key_paste.ts";
import { licenseState } from "./license_state.ts";

/** What a changed license means for the rest of the page. */
export interface LicenseEffects {
  apply(status: LicenseStatus): void;
  activated(): Promise<void>;
  deactivated(status: LicenseStatus): Promise<void>;
}

function localDate(value: string): string {
  if (!value) return "";
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? value : date.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
}

function expiryText(status: LicenseStatus): string {
  if (status.licenseKind === "beta" && status.state === "licensed") return "Public beta access renews daily and can end when the beta closes.";
  if (!status.expiresAt) return "";
  const verb = status.state === "trial" ? "Ends" : status.state === "expired" ? "Expired" : "Renews";
  return `${verb}: ${localDate(status.expiresAt)}`;
}

function buyButton(): HTMLButtonElement {
  const buy = element("button", "", "Buy license");
  buy.addEventListener("click", () => void openExternal("https://mountlet.app/#pricing"));
  return buy;
}

/** A copy button that also shows whether the clipboard holds the key now. */
function copyKeyButton(key: HTMLInputElement, content: HTMLElement): HTMLButtonElement {
  const copy = actionIcon("", "Copy");
  copy.classList.add("license-key-button");
  copy.disabled = !key.value;
  let checks = 0;
  const update = async () => {
    const check = ++checks;
    let copied = false;
    try { copied = Boolean(key.value.trim()) && (await clipboardText()).trim() === key.value.trim(); } catch { copied = false; }
    if (check !== checks) return;
    copy.classList.toggle("copied", copied);
    copy.title = copied ? "Copied to clipboard." : "Copy the license key.";
  };
  copy.addEventListener("click", async () => { await navigator.clipboard.writeText(key.value.trim()); await update(); });
  copy.addEventListener("focus", () => void update());
  key.addEventListener("input", () => { copy.disabled = !key.value; void update(); });
  const onWindowFocus = () => void update();
  window.addEventListener("focus", onWindowFocus);
  const onCopy = () => window.setTimeout(() => void update(), 50);
  document.addEventListener("copy", onCopy);
  const timer = window.setInterval(() => { if (document.hasFocus()) void update(); }, 400);
  const observer = new MutationObserver(() => {
    if (copy.isConnected) return;
    window.removeEventListener("focus", onWindowFocus);
    document.removeEventListener("copy", onCopy);
    window.clearInterval(timer);
    observer.disconnect();
  });
  observer.observe(content, { childList: true });
  void update();
  return copy;
}

function field(label: string, control: HTMLElement): HTMLElement {
  const row = element("label", "dialog-field");
  row.append(element("span", "", label), control);
  return row;
}

export async function showLicense(effects: LicenseEffects): Promise<void> {
  closeOpenDialog();
  const { layer, dialog, actions, show, close } = createDialog("license-dialog", "License");
  const content = element("div", "license-content");
  content.append(element("p", "dialog-status", "Checking license…"));
  const done = element("button", "primary", "Close");
  done.addEventListener("click", close);
  actions.append(done);
  dialog.append(content, actions);
  show(done);

  const render = async (status: LicenseStatus, defaultDeviceLabel: string): Promise<void> => {
    if (!layer.isConnected) return;
    effects.apply(status);
    const licensed = status.state === "licensed";
    content.replaceChildren(element("p", `license-summary${status.state === "expired" ? " error" : ""}`, status.summary));
    const expiry = expiryText(status);
    if (expiry) content.append(element("p", "license-expiry", expiry));

    const key = element("input");
    key.value = status.licenseKey;
    key.placeholder = "MNT-…";
    key.readOnly = licensed;
    const paste = actionIcon("", "Paste");
    paste.classList.add("license-key-button");
    paste.disabled = key.readOnly;
    paste.title = key.readOnly ? "Deactivate this device before changing the license key." : "Paste a license key from the clipboard.";
    bindLicenseKeyPaste(key, paste, clipboardText, error => showError("Paste license key", error));
    const keyControls = element("span", "license-key-controls");
    keyControls.append(key, copyKeyButton(key, content), paste);

    const device = element("input");
    device.value = status.deviceLabel || defaultDeviceLabel;
    device.placeholder = defaultDeviceLabel;
    device.disabled = licensed;

    const activate = element("button", "primary", "Activate");
    activate.disabled = licensed || !key.value;
    activate.dataset.dialogConfirm = "true";
    key.addEventListener("input", () => { activate.disabled = !key.value || licensed; });
    activate.addEventListener("click", async () => {
      activate.disabled = true;
      try {
        const next = await activateLicense(key.value, device.value);
        effects.apply(next);
        await effects.activated();
        await render(next, device.value || defaultDeviceLabel);
        showToast("Mountlet is activated on this device.");
      } catch (error) { await showError("License activation", error); }
      finally { activate.disabled = false; }
    });
    const controls = element("div", "license-controls");
    controls.append(activate);
    if (!licensed) controls.append(buyButton());
    const form = element("div", "license-form");
    form.append(field("License key", keyControls), field("Device name", device), controls);
    content.append(form);

    // The public beta key is shared by every beta user. Its server-side device
    // records are not meaningful account data and must not be exposed here.
    if (licensed && status.licenseKind !== "beta") content.append(await deviceSection(status, defaultDeviceLabel));
  };

  const deactivateThisDevice = async (id: string | undefined, defaultDeviceLabel: string) => {
    await deactivateLicenseDevice(id);
    const next = await licenseStatus();
    await effects.deactivated(next);
    await render(next, defaultDeviceLabel);
  };

  const deviceSection = async (status: LicenseStatus, defaultDeviceLabel: string): Promise<HTMLElement> => {
    const section = element("section", "license-device-section");
    const headingText = element("strong", "", "Activated devices");
    const addDevices = element("button", "", "+ Add devices");
    addDevices.addEventListener("click", () => void openExternal(`https://mountlet.app/?license_action=add_devices&license_key=${encodeURIComponent(status.licenseKey)}#pricing`));
    const heading = element("div", "license-device-heading");
    heading.append(headingText, addDevices);
    section.append(heading);
    try {
      const result = await licenseDevices();
      const devices = Array.isArray(result.devices) ? result.devices as Array<Record<string, unknown>> : [];
      const used = Number(result.usedDevices ?? devices.length);
      const maximum = Number(result.maxDevices ?? status.maxDevices);
      headingText.textContent = `Activated devices (${used}${maximum ? `/${maximum}` : ""})`;
      const list = element("div", "license-devices");
      if (!devices.length) list.append(element("p", "license-devices-empty", "No activated devices were returned."));
      for (const item of devices) {
        const label = String(item.deviceLabel ?? item.device_label ?? item.label ?? "Unnamed device");
        const meta = [item.platform, localDate(String(item.activatedAt ?? item.activated_at ?? "")), item.current ? "current" : ""].filter(Boolean).join(" · ");
        const text = element("span");
        text.append(element("strong", "", label));
        if (meta) text.append(element("small", "", meta));
        const remove = element("button", "", item.current ? "Deactivate this device" : "Deactivate");
        remove.addEventListener("click", async () => {
          const id = String(item.deviceId ?? item.device_id ?? item.id ?? "");
          if (!await confirmOwned("Deactivate device?", `Deactivate ${label} and free one device slot?`, "Deactivate")) return;
          if (item.current) { await deactivateThisDevice(id, defaultDeviceLabel); return; }
          await deactivateLicenseDevice(id);
          await render(licenseState.current ?? await licenseStatus(), defaultDeviceLabel);
        });
        const row = element("div", "license-device");
        row.append(text, remove);
        list.append(row);
      }
      section.append(list);
    } catch (error) { section.append(element("p", "dialog-status error", String(error))); }
    const deactivate = element("button", "", "Deactivate this device");
    deactivate.addEventListener("click", async () => {
      if (!await confirmOwned("Deactivate this device?", "Deactivate this Mountlet installation and free one device slot?", "Deactivate")) return;
      await deactivateThisDevice(undefined, defaultDeviceLabel);
    });
    section.append(deactivate);
    return section;
  };

  const deviceLabel = bounded(licenseDefaultDeviceLabel(), 5000, "Could not identify this device.").catch(() => "This device");
  const cached = licenseState.current;
  if (cached) await render(cached, cached.deviceLabel || "This device");
  const revision = licenseState.revision;
  try {
    const [status, defaultDeviceLabel] = await Promise.all([
      bounded(licenseStatus(), 15000, "License status timed out. Please try again."),
      deviceLabel,
    ]);
    // The user may have activated or deactivated in the meantime.
    if (revision === licenseState.revision) await render(status, defaultDeviceLabel);
  } catch (error) {
    if (!content.querySelector(".license-summary")) content.replaceChildren(element("p", "dialog-status error", String(error)), buyButton());
  }
}
