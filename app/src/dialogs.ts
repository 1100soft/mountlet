// What all dialogs share: the layer over the page, the focus inside it, and the short
// questions and messages.

import { element } from "./dom.ts";
import { describeRemoteFailure } from "./remote_auth.ts";
import { bindScaledSelect } from "./scaled_select.ts";

const FOCUSABLE = "button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex='-1'])";

/** Keeps the focus inside the dialog, and resolves when the layer has left the page, also if another dialog replaced it. */
function trapModalFocus(layer: HTMLElement, dialog: HTMLElement, defaultFocus: HTMLElement): Promise<void> {
  const app = document.querySelector<HTMLElement>("#app");
  app?.setAttribute("inert", "");
  // The window grows with a dialog that does not fit.
  const announce = () => document.dispatchEvent(new Event("mountlet-modal-change"));
  const sizeObserver = new ResizeObserver(announce);
  sizeObserver.observe(dialog);
  queueMicrotask(announce);
  const removed = new Promise<void>(resolve => {
    const observer = new MutationObserver(() => {
      if (layer.isConnected) return;
      if (!document.querySelector(".modal-layer")) app?.removeAttribute("inert");
      announce();
      observer.disconnect();
      sizeObserver.disconnect();
      resolve();
    });
    observer.observe(document.body, { childList: true });
  });
  const cancel = () => {
    const button = dialog.querySelector<HTMLButtonElement>("[data-dialog-cancel]");
    if (button && !button.disabled) button.click(); else layer.remove();
  };
  layer.addEventListener("keydown", event => {
    event.stopPropagation();
    if (event.defaultPrevented) return;
    if (event.key === "Escape") {
      event.preventDefault();
      cancel();
    } else if (event.key === "Enter" && !(event.target instanceof HTMLTextAreaElement) && !(event.target instanceof HTMLButtonElement)) {
      const confirm = dialog.querySelector<HTMLButtonElement>("[data-dialog-confirm], .dialog-actions .primary");
      if (confirm && !confirm.disabled) { event.preventDefault(); confirm.click(); }
    } else if (event.key === "Tab") {
      const items = [...dialog.querySelectorAll<HTMLElement>(FOCUSABLE)].filter(item => !item.closest("[hidden], [inert]"));
      const leaving = event.shiftKey ? items[0] : items[items.length - 1];
      if (!leaving || document.activeElement !== leaving) return;
      event.preventDefault();
      (event.shiftKey ? items[items.length - 1] : items[0]).focus();
    }
  });
  layer.addEventListener("mousedown", event => { if (event.target === layer && layer.isConnected) cancel(); });
  window.focus();
  queueMicrotask(() => defaultFocus.focus());
  return removed;
}

export function closeOpenDialog(): void {
  document.querySelector(".modal-layer")?.remove();
}

/**
 * Makes a dialog with a title. The caller appends the content and `actions`, and `show`
 * puts it on the page. Escape and a click beside the dialog press the button that has
 * `data-dialog-cancel`. Enter presses the one with `data-dialog-confirm`.
 */
export function createDialog(className: string, title: string) {
  const layer = element("div", "modal-layer");
  const dialog = element("section", `modal-dialog ${className}`);
  dialog.setAttribute("role", "dialog");
  dialog.setAttribute("aria-modal", "true");
  dialog.setAttribute("aria-label", title);
  dialog.append(element("h2", "", title));
  layer.append(dialog);
  const close = () => layer.remove();
  return {
    layer, dialog, close,
    actions: element("div", "dialog-actions"),
    /** Resolves when the dialog has left the page. */
    show(focus: HTMLElement): Promise<void> { document.body.append(layer); return trapModalFocus(layer, dialog, focus); },
    closeButton(label = "Close", className = "primary"): HTMLButtonElement {
      const button = element("button", className, label);
      button.type = "button";
      button.dataset.dialogCancel = "true";
      button.addEventListener("click", close);
      return button;
    },
  };
}

interface Question {
  title: string;
  message: string;
  confirmLabel?: string;
  /** Null for a message that has only one button. */
  cancelLabel?: string | null;
  /** Asks for a text, or for one of `choices`. */
  input?: { value: string; selectBaseName?: boolean; password?: boolean; choices?: ReadonlyArray<{ value: string; label: string }> };
}

function answerField({ value, password, choices }: NonNullable<Question["input"]>): HTMLInputElement | HTMLSelectElement {
  if (!choices?.length) {
    const field = element("input");
    field.type = password ? "password" : "text";
    field.value = value;
    return field;
  }
  const field = bindScaledSelect(element("select"));
  for (const choice of choices) field.add(new Option(choice.label, choice.value));
  if (value && !choices.some(choice => choice.value === value)) field.add(new Option(value, value));
  field.value = value;
  return field;
}

/**
 * Asks above any open dialog, which stays. Resolves with the text of the input, or true
 * without one, and with false when canceled or replaced by another question.
 */
function ask({ title, message, confirmLabel = "OK", cancelLabel = "Cancel", input }: Question): Promise<string | boolean> {
  document.querySelector(".owned-dialog-layer")?.remove();
  const { layer, dialog, actions, show, close, closeButton } = createDialog("owned-dialog", title);
  layer.classList.add("owned-dialog-layer");
  dialog.append(element("p", "dialog-message", message));
  const field = input ? answerField(input) : null;
  if (field) dialog.append(field);
  const confirm = element("button", "primary", confirmLabel);
  confirm.dataset.dialogConfirm = "true";
  const cancel = cancelLabel === null ? null : closeButton(cancelLabel, "");
  if (cancel) actions.append(cancel);
  actions.append(confirm);
  dialog.append(actions);

  let answer: string | boolean = false;
  confirm.addEventListener("click", () => { answer = field ? field.value : true; close(); });
  const closed = show(field ?? cancel ?? confirm);
  if (field instanceof HTMLInputElement) {
    const dot = input?.selectBaseName ? field.value.lastIndexOf(".") : 0;
    field.setSelectionRange(0, dot > 0 ? dot : field.value.length);
  }
  return closed.then(() => answer);
}

export async function showError(title: string, error: unknown): Promise<void> {
  const failure = describeRemoteFailure(error);
  if (failure.silent) return;
  await ask({ title, message: failure.message, confirmLabel: "Close", cancelLabel: null });
}

export async function confirmOwned(title: string, message: string, confirmLabel = "Yes"): Promise<boolean> {
  return await ask({ title, message, confirmLabel, cancelLabel: "No" }) === true;
}

export async function promptOwned(title: string, message: string, value: string, selectBaseName = false): Promise<string | null> {
  const result = await ask({ title, message, input: { value, selectBaseName } });
  return typeof result === "string" ? result : null;
}

export async function promptWizardOption(title: string, message: string, value: string, password: boolean, choices: Array<{ value: string; label: string }>): Promise<string | null> {
  const result = await ask({ title, message, input: { value, password, choices: choices.length ? choices : undefined }, confirmLabel: "Continue" });
  return typeof result === "string" ? result : null;
}
