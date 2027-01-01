// Controls and rows for the forms of remotes and the app settings.

import { element } from "./dom.ts";
import { bindScaledSelect } from "./scaled_select.ts";

export type Choices = ReadonlyArray<readonly [value: string, label: string]>;
export type FormField = HTMLInputElement | HTMLSelectElement;

export function settingsRow(label: string, control: HTMLElement): HTMLLabelElement {
  const row = element("label", "settings-row");
  row.append(element("span", "settings-label", label), control);
  return row;
}

export function textInput(placeholder = "", type: "text" | "password" | "number" = "text"): HTMLInputElement {
  const field = element("input", "settings-input");
  field.type = type;
  field.placeholder = placeholder;
  return field;
}

export function checkbox(checked = false): HTMLInputElement {
  const field = element("input");
  field.type = "checkbox";
  field.checked = checked;
  return field;
}

/** For an option as rclone writes it. */
export const isOn = (value: string): boolean => ["true", "1", "yes", "on"].includes(value.toLowerCase());

export function checkRow(field: HTMLInputElement, label: string, title: string): HTMLLabelElement {
  const row = element("label", "settings-check");
  row.append(field, element("span", "", label));
  row.title = title;
  return row;
}

export function selectInput(choices: Choices, value?: string): HTMLSelectElement {
  const field = bindScaledSelect(element("select", "settings-input"));
  for (const [key, label] of choices) field.append(new Option(label, key));
  if (value !== undefined) field.value = value;
  return field;
}

/** Selects the value, and adds it if it is not in the list. A saved value must not get lost. */
export function selectSaved(field: HTMLSelectElement, value: string, label = value): void {
  if (![...field.options].some(option => option.value === value)) field.add(new Option(label, value));
  field.value = value;
}

/** Two choices side by side. The first is chosen. Returns the two buttons in `inputs`. */
export function radioPair(name: string, choices: ReadonlyArray<readonly [label: string, detail?: string]>): { control: HTMLElement; inputs: HTMLInputElement[] } {
  const control = element("div", "window-mode-choices");
  const inputs = choices.map(([label, detail], index) => {
    const field = element("input");
    field.type = "radio";
    field.name = name;
    field.checked = index === 0;
    const choice = element("label", "window-mode-choice");
    choice.append(field, element("strong", "", label));
    if (detail) choice.append(element("small", "", detail));
    control.append(choice);
    return field;
  });
  return { control, inputs };
}

export function textButton(label: string, run: () => void, className = ""): HTMLButtonElement {
  const button = element("button", className, label);
  button.type = "button";
  button.addEventListener("click", run);
  return button;
}

/** Whether a control of the form differs from when this was called. */
export function changeCheck(form: HTMLFormElement): () => boolean {
  const state = () => JSON.stringify([...form.querySelectorAll<FormField>("input, select")]
    .map(field => field instanceof HTMLInputElement && ["checkbox", "radio"].includes(field.type) ? field.checked : field.value));
  const before = state();
  return () => state() !== before;
}
