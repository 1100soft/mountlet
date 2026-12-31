// The Keyboard shortcuts dialog: the fixed keys, and up to three keys of the user's choice
// for each action. It only edits: `app_settings.ts` saves the result.

import { closeOpenDialog, createDialog, showError } from "./dialogs.ts";
import { element } from "./dom.ts";
import type { AppSettings } from "./model.ts";
import { normalizeShortcut, portableShortcut, resolveShortcutSettings, SHORTCUT_DEFAULTS, SHORTCUTS } from "./shortcuts.ts";

const KEYS_PER_ACTION = 3;
const customizable = SHORTCUTS.filter(item => item.customizable);

/** The same key may do different things in the two panes, but only one in each. */
function findConflicts(shortcuts: Record<string, string[]>): { messages: string[]; keys: Set<string> } {
  const messages = new Set<string>();
  const keys = new Set<string>();
  for (const [pane, scope] of [["Remote list", "remote"], ["File browser", "browser"]]) {
    const taken = new Map<string, string>();
    for (const { key: action, label } of customizable.filter(item => item.scope === "common" || item.scope === scope)) {
      for (const shortcut of shortcuts[action]) {
        const key = normalizeShortcut(shortcut);
        const other = taken.get(key);
        if (other === undefined) { taken.set(key, label); continue; }
        messages.add(`${pane}: ${shortcut} is assigned to ${other} and ${label}.`);
        keys.add(key);
      }
    }
  }
  return { messages: [...messages], keys };
}

function group(className: string, title: string, rows: HTMLElement[]): HTMLElement {
  const box = element("fieldset", className);
  box.append(element("legend", "", title), ...rows);
  return box;
}

function fixedRow(keys: readonly string[], label: string): HTMLElement {
  const row = element("div", "fixed-shortcut-row");
  row.append(element("strong", "", keys.join(" / ")), element("span", "", label));
  return row;
}

/** Takes the pressed key as its value. Backspace and Delete clear it. */
function shortcutInput(index: number, changed: () => void): HTMLInputElement {
  const input = element("input", "shortcut-input");
  input.readOnly = true;
  input.title = `Alternative shortcut ${index + 1}`;
  input.addEventListener("keydown", event => {
    event.preventDefault();
    event.stopPropagation();
    if (event.key === "Backspace" || event.key === "Delete") input.value = "";
    else input.value = portableShortcut(event) || input.value;
    changed();
  });
  return input;
}

export function openShortcutDialog(settings: AppSettings, saveSettings: (settings: AppSettings) => Promise<void>): void {
  closeOpenDialog();
  const { dialog, actions, show, close, closeButton } = createDialog("shortcuts-dialog", "Keyboard shortcuts");

  const fields = new Map(customizable.map(({ key }) =>
    [key, Array.from({ length: KEYS_PER_ACTION }, (_, index) => shortcutInput(index, () => update()))]));
  const fill = (shortcuts: Record<string, string[]>) => {
    for (const [action, inputs] of fields) inputs.forEach((input, index) => { input.value = shortcuts[action][index] ?? ""; });
  };
  const read = (): Record<string, string[]> =>
    Object.fromEntries([...fields].map(([action, inputs]) => [action, inputs.map(input => input.value.trim()).filter(Boolean)]));
  const actionRow = (action: string, label: string) => {
    const row = element("label", "shortcut-row");
    row.append(element("span", "", label), ...fields.get(action)!);
    return row;
  };

  const groups = [...new Set(customizable.map(item => item.group))].map(title =>
    group("shortcut-subgroup", title, customizable.filter(item => item.group === title).map(item => actionRow(item.key, item.label))));
  const scroll = element("div", "shortcuts-scroll");
  scroll.append(
    group("shortcut-group", "Fixed inputs", SHORTCUTS.flatMap(item => item.fixed ? [fixedRow(item.fixed, item.label)] : [])),
    group("shortcut-group", "Alternative inputs", groups),
  );
  const conflict = element("div", "shortcut-conflict");
  const restore = element("button", "", "Restore defaults");
  const cancel = closeButton("Cancel", "");
  const save = element("button", "primary", "Save");
  actions.append(restore, cancel, save);
  dialog.append(scroll, conflict, actions);

  fill(resolveShortcutSettings(settings.shortcuts));
  const before = JSON.stringify(read());
  let saving = false;
  const update = () => {
    const shortcuts = read();
    const { messages, keys } = findConflicts(shortcuts);
    conflict.textContent = messages.slice(0, 2).join("\n");
    save.disabled = saving || messages.length > 0 || JSON.stringify(shortcuts) === before;
    for (const input of [...fields.values()].flat()) input.classList.toggle("conflict", keys.has(normalizeShortcut(input.value)));
  };
  restore.addEventListener("click", () => { fill(SHORTCUT_DEFAULTS); update(); });
  save.addEventListener("click", async () => {
    saving = true;
    update();
    try { await saveSettings({ ...settings, shortcuts: read() }); close(); }
    catch (error) { await showError("Keyboard shortcuts", error); }
    finally { saving = false; update(); }
  });
  update();
  void show(cancel);
}
