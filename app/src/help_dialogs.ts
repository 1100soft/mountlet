// The output of rclone, About, and the report of a bug or crash.

import { appVersion, bugReportPreview, markCrashReported, openExternal, rcloneOutput, submitBugReport, unreportedCrash } from "./backend.ts";
import { closeOpenDialog, createDialog, promptWizardOption } from "./dialogs.ts";
import { bounded, element } from "./dom.ts";
import { licenseLocked } from "./license_state.ts";

export async function showRcloneOutput(): Promise<void> {
  closeOpenDialog();
  const { dialog, actions, show, close } = createDialog("output-dialog", "rclone output");
  const output = element("pre", "rclone-output", await rcloneOutput());
  output.tabIndex = 0;
  const copy = element("button", "", "Copy");
  copy.addEventListener("click", () => void navigator.clipboard.writeText(output.textContent ?? ""));
  const refresh = element("button", "", "Refresh");
  refresh.addEventListener("click", async () => { output.textContent = await rcloneOutput(); output.scrollTop = output.scrollHeight; });
  const done = element("button", "primary", "Close");
  done.addEventListener("click", close);
  actions.append(copy, refresh, done);
  dialog.append(output, actions);
  void show(done);
}

export async function showAbout(): Promise<void> {
  closeOpenDialog();
  const { dialog, actions, show, close } = createDialog("about-dialog", "About Mountlet");
  const version = element("p", "about-version", "Version …");
  const website = element("button", "", "Website");
  website.addEventListener("click", () => void openExternal("https://mountlet.app"));
  const done = element("button", "primary", "Close");
  done.addEventListener("click", close);
  actions.append(website, done);
  dialog.append(element("p", "about-product", "Mountlet"), version, element("p", "", "Cloud storage access from your desktop."), actions);
  void show(done);
  try { version.textContent = `Version ${await bounded(appVersion(), 5000, "Version is unavailable.")}`; }
  catch (error) { version.textContent = String(error); }
}

function field(label: string, control: HTMLElement, className = "dialog-field"): HTMLLabelElement {
  const row = element("label", className);
  row.append(element("span", "", label), control);
  return row;
}

/** With `crash`, the log of a crash, this is a crash report instead of a bug report. */
export function reportBug(crash = ""): void {
  closeOpenDialog();
  const kind = crash ? "crash" : "bug";
  const { dialog, actions, show, close } = createDialog("report-dialog", crash ? "Crash report" : "Report bug");

  const contact = element("input");
  contact.type = "email";
  contact.autocomplete = "email";
  const message = element("textarea", "report-message");
  message.placeholder = "Describe what you expected, what happened, and how to reproduce it.";
  if (crash) message.value = "Mountlet closed unexpectedly. Please describe what you were doing.";
  const logs = element("input");
  logs.type = "checkbox";
  logs.checked = true;
  const logsLabel = element("label", "report-logs");
  logsLabel.append(logs, document.createTextNode(" Include recent diagnostics and rclone output"));
  const fields = element("div", "report-fields");
  fields.append(field("Contact email (optional)", contact), field("What happened?", message), logsLabel);
  const preview = element("pre", "rclone-output", "Preparing report…");
  preview.tabIndex = 0;
  const status = element("p", "dialog-status");

  const send = element("button", "primary", "Send");
  send.addEventListener("click", async () => {
    send.disabled = true;
    status.textContent = "Sending report…";
    try {
      const url = await bounded(submitBugReport(kind, message.value, contact.value, logs.checked, crash), 20000, "Sending the report timed out. Please try again.");
      status.textContent = url ? `Report sent: ${url}` : "Report sent. Thank you.";
      if (url) {
        const open = element("button", "", "Open report");
        open.addEventListener("click", () => void openExternal(url));
        actions.prepend(open);
      }
    } catch (error) { status.textContent = String(error); send.disabled = false; }
  });
  const done = element("button", "", "Close");
  done.addEventListener("click", close);
  actions.append(send, done);

  // The preview must be exactly what will be sent, so the native side makes it.
  let previewGeneration = 0;
  let previewTimer = 0;
  const updatePreview = () => {
    const generation = ++previewGeneration;
    window.clearTimeout(previewTimer);
    previewTimer = window.setTimeout(async () => {
      const text = await bounded(bugReportPreview(kind, message.value, contact.value, logs.checked, crash), 8000, "Report preview timed out.")
        .catch(error => `Could not prepare report preview: ${String(error)}`);
      if (generation === previewGeneration) preview.textContent = text;
    }, 100);
  };
  message.addEventListener("input", updatePreview);
  contact.addEventListener("input", updatePreview);
  logs.addEventListener("change", updatePreview);

  dialog.append(
    element("p", "", "Review the report before sending. Redacted diagnostics can still include file paths, remote names, and filenames."),
    fields, field("Report preview", preview, "dialog-field report-preview-field"), status, actions,
  );
  updatePreview();
  void show(done);
}

/** Asks what to do about a crash of the previous run, if there was one. */
export async function askAboutCrash(): Promise<void> {
  const crash = await unreportedCrash().catch(() => "");
  if (!crash || licenseLocked()) return;
  const choice = await promptWizardOption(
    "Mountlet closed unexpectedly",
    "Mountlet found a crash log from the previous run. You can keep using the app or review and send it.",
    "later", false,
    [{ value: "review", label: "Review report" }, { value: "ignore", label: "Ignore this crash" }, { value: "later", label: "Later" }],
  );
  if (choice === "review") reportBug(crash);
  else if (choice === "ignore") await markCrashReported(crash);
}
