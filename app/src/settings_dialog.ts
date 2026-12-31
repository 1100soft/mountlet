// The App settings dialog. It only edits: `app_settings.ts` saves and applies the result.

import type { FileManagerOption } from "./backend.ts";
import { closeOpenDialog, createDialog, showError } from "./dialogs.ts";
import { element } from "./dom.ts";
import { checkbox, checkRow, radioPair, selectInput, selectSaved, settingsRow, textInput, type Choices } from "./form_fields.ts";
import type { AppSettings, Remote } from "./model.ts";

interface SettingsDialogOptions {
  fileManagers: readonly FileManagerOption[];
  wayland: boolean;
  /** The page to open instead of the first. */
  initialPage?: string;
}

const OPEN_FOLDER_CHOICES: Choices = [
  ["current_desktop", "Current desktop"], ["existing_window", "Any existing file manager window"],
  ["new_window", "New window"], ["file-manager-service", "File manager service"], ["default", "System default"],
];

function filled(value: string | number, type: "text" | "number" = "number"): HTMLInputElement {
  const field = textInput("", type);
  field.value = String(value);
  return field;
}

const numberIn = (field: HTMLInputElement): number => Math.max(0, Number(field.value) || 0);
const warning = (text: string): HTMLElement => element("p", "settings-warning", text);

function tabbedPages() {
  const tabs = element("div", "settings-tabs");
  const pages = element("div", "settings-pages");
  const open = (name: string) => {
    for (const tab of tabs.querySelectorAll("button")) tab.classList.toggle("active", tab.textContent === name);
    for (const page of pages.querySelectorAll<HTMLElement>(".settings-page")) page.hidden = page.inert = page.dataset.page !== name;
  };
  const add = (name: string, ...content: HTMLElement[]) => {
    const tab = element("button", "settings-tab", name);
    tab.type = "button";
    tab.addEventListener("click", () => open(name));
    tabs.append(tab);
    const page = element("div", "settings-page");
    page.dataset.page = name;
    page.append(...content);
    pages.append(page);
  };
  return { tabs, pages, add, open };
}

function fileManagerField(managers: readonly FileManagerOption[], saved: string): HTMLSelectElement {
  const field = selectInput(managers.length ? managers.map(manager => [manager.identifier, manager.label] as const) : [["", "System default"]]);
  if (saved) selectSaved(field, saved);
  else field.value = managers.find(manager => manager.isSystemDefault)?.identifier ?? "";
  return field;
}

export function openAppSettingsDialog(
  initial: AppSettings,
  remotes: readonly Remote[],
  onSave: (settings: AppSettings) => Promise<void>,
  { fileManagers, wayland, initialPage = "General" }: SettingsDialogOptions,
): void {
  closeOpenDialog();
  const { dialog, actions, show, close, closeButton } = createDialog("app-settings-dialog", "App settings");

  const startAtLogin = checkbox(initial.startAtLogin);
  const mountBase = filled(initial.mountBase, "text");
  const windowMode = radioPair("window-mode", [
    ["Single window", "Dock files beside the remote list."],
    ["Multiple windows", "Open Mountlet Files as a separate window."],
  ]);
  const [single, multiple] = windowMode.inputs;
  multiple.disabled = wayland;
  multiple.checked = !wayland && initial.windowMode !== "single";
  single.checked = !multiple.checked;
  const theme = selectInput([["system", "System"], ["light", "Light"], ["dark", "Dark"]], initial.theme);

  const autoMount = checkbox(initial.autoMount);
  const autoMountDelay = filled(initial.autoMountDelay);
  const fileManager = fileManagerField(fileManagers, initial.fileManager);
  const openFolderBehavior = selectInput(OPEN_FOLDER_CHOICES, initial.openFolderBehavior);
  const focusFileManager = checkbox(initial.focusFileManager);

  const integratedFileEdits = checkbox(initial.integratedFileEdits);
  const fileListMaxItems = filled(initial.fileListMaxItems > 0 ? initial.fileListMaxItems : "");
  fileListMaxItems.placeholder = "No limit";
  fileListMaxItems.title = "Maximum file items visible at once. Leave blank or use 0 to fill the available height.";
  const remoteCheckInterval = filled(initial.remoteCheckInterval);
  remoteCheckInterval.title = "Seconds between background checks for cloud-side changes in cached and offline files. Use 0 for manual sync only.";

  const configSyncRemote = selectInput(
    [["", "Not set"], ...remotes.map(remote => [remote.id, `${remote.name} (${remote.providerLabel})`] as const)],
    initial.configSyncRemote,
  );
  const configSyncPath = filled(initial.configSyncPath, "text");

  const noticeInfoDisplay = selectInput([["tray", "Tray notification"], ["dialog", "Dialog"], ["off", "Off"]], initial.noticeInfoDisplay);
  const noticeImportantDisplay = selectInput([["dialog", "Dialog"], ["tray", "Tray notification"], ["off", "Off"]], initial.noticeImportantDisplay);
  const noticeCheckInterval = filled(initial.noticeCheckInterval);

  const { tabs, pages, add, open } = tabbedPages();
  add("General",
    checkRow(startAtLogin, "Start Mountlet when I log in", "Start Mountlet automatically after signing in."),
    settingsRow("App folder", mountBase),
    settingsRow("Window mode", windowMode.control),
    ...(wayland ? [warning("Wayland requires a single window.")] : []),
    settingsRow("Theme", theme));
  add("Mounting",
    checkRow(autoMount, "Auto-mount by default", "Mount remotes automatically unless a remote overrides it."),
    settingsRow("Auto-mount delay", autoMountDelay),
    settingsRow("File manager", fileManager),
    settingsRow("Open folders", openFolderBehavior),
    checkRow(focusFileManager, "Focus file manager", "Bring the file manager forward after opening a mount folder."));
  add("Files",
    checkRow(integratedFileEdits, "Allow edits in Mountlet Files", "Allow direct copy, move, delete, drag-and-drop, and folder creation in Mountlet Files."),
    settingsRow("Maximum visible items", fileListMaxItems),
    settingsRow("Cloud check interval", remoteCheckInterval),
    warning("Mountlet file edits are direct, permanent, and not undoable."));
  add("Config Sync",
    settingsRow("Remote", configSyncRemote),
    settingsRow("Path", configSyncPath));
  add("Notifications",
    settingsRow("Info", noticeInfoDisplay),
    settingsRow("Important", noticeImportantDisplay),
    settingsRow("Check interval", noticeCheckInterval),
    warning("Critical notices are always shown."));
  open(initialPage);

  const read = (): AppSettings => ({
    ...initial,
    startAtLogin: startAtLogin.checked,
    mountBase: mountBase.value.trim(),
    windowMode: single.checked ? "single" : "multiple",
    theme: theme.value as AppSettings["theme"],
    autoMount: autoMount.checked,
    autoMountDelay: numberIn(autoMountDelay),
    fileManager: fileManager.value,
    openFolderBehavior: openFolderBehavior.value,
    focusFileManager: focusFileManager.checked,
    integratedFileEdits: integratedFileEdits.checked,
    fileListMaxItems: Math.trunc(numberIn(fileListMaxItems)),
    remoteCheckInterval: numberIn(remoteCheckInterval),
    configSyncRemote: configSyncRemote.value,
    configSyncPath: configSyncPath.value.trim() || "Mountlet/config.mountlet",
    noticeInfoDisplay: noticeInfoDisplay.value as AppSettings["noticeInfoDisplay"],
    noticeImportantDisplay: noticeImportantDisplay.value as AppSettings["noticeImportantDisplay"],
    noticeCheckInterval: numberIn(noticeCheckInterval),
  });
  const before = JSON.stringify(read());

  const cancel = closeButton("Cancel", "");
  const save = element("button", "primary", "Save");
  save.type = "button";
  save.dataset.dialogConfirm = "true";
  let saving = false;
  const update = () => { save.disabled = saving || JSON.stringify(read()) === before; };
  dialog.addEventListener("input", update);
  dialog.addEventListener("change", update);
  save.addEventListener("click", async () => {
    saving = true;
    update();
    try { await onSave(read()); close(); }
    catch (error) { await showError("App settings", error); }
    finally { saving = false; update(); }
  });
  update();
  actions.append(cancel, save);
  dialog.append(tabs, pages, actions);
  void show(cancel);
}
