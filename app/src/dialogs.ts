// What all dialogs share: the layer over the page, the focus inside it, the drop-down
// that follows the zoom, and the short questions and messages.

import { element } from "./dom.ts";
import { describeRemoteFailure } from "./remote_auth.ts";

const FOCUSABLE = "button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex='-1'])";
let closeScaledSelect: (() => void) | null = null;

export function bindScaledSelect(select: HTMLSelectElement): HTMLSelectElement {
  if (select.dataset.scaledSelect === "true") return select;
  select.dataset.scaledSelect = "true";
  const open = () => {
    if (select.disabled) return;
    closeScaledSelect?.();
    document.querySelector(".select-menu")?.remove();
    const menu = element("div", "select-menu context-menu");
    const rect = select.getBoundingClientRect();
    menu.style.left = `${rect.left}px`;
    menu.style.top = `${rect.bottom}px`;
    menu.style.minWidth = `${Math.max(rect.width, 120)}px`;
    const options = [...select.options].filter(option => !option.hidden);
    let active = options.findIndex(option => option.index === select.selectedIndex && !option.disabled);
    if (active < 0) active = options.findIndex(option => !option.disabled);
    const items: HTMLButtonElement[] = [];
    let observer: MutationObserver | null = null;
    const position = () => {
      if (!select.isConnected) { close(); return; }
      const anchor = select.getBoundingClientRect();
      const viewport = window.visualViewport;
      const left = viewport?.offsetLeft ?? 0, top = viewport?.offsetTop ?? 0;
      const width = viewport?.width ?? window.innerWidth, height = viewport?.height ?? window.innerHeight;
      const margin = 6, bottom = top + height - margin;
      const below = Math.max(0, bottom - anchor.bottom), above = Math.max(0, anchor.top - top - margin);
      menu.style.minWidth = `${Math.min(Math.max(anchor.width, 120), Math.max(0, width - margin * 2))}px`;
      menu.style.maxWidth = `${Math.max(0, width - margin * 2)}px`;
      menu.style.maxHeight = "min(50vh, calc(280px * var(--zoom)))";
      const desired = menu.getBoundingClientRect().height;
      const upwards = desired > below && above > below;
      menu.style.maxHeight = `${Math.min(desired, upwards ? above : below)}px`;
      const size = menu.getBoundingClientRect();
      menu.style.left = `${Math.max(left + margin, Math.min(anchor.left, left + width - size.width - margin))}px`;
      menu.style.top = `${Math.max(top + margin, Math.min(upwards ? anchor.top - size.height : anchor.bottom, bottom - size.height))}px`;
    };
    const onScroll = (event: Event) => { if (!(event.target instanceof Node && menu.contains(event.target))) position(); };
    const close = () => {
      observer?.disconnect();
      menu.remove();
      if (closeScaledSelect === close) closeScaledSelect = null;
      window.removeEventListener("mousedown", onPointer, true);
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("resize", position);
      document.removeEventListener("scroll", onScroll, true);
      window.visualViewport?.removeEventListener("resize", position);
      window.visualViewport?.removeEventListener("scroll", position);
    };
    closeScaledSelect = close;
    const choose = (index: number) => {
      if (!options[index] || options[index].disabled) return;
      select.selectedIndex = options[index].index;
      select.dispatchEvent(new Event("input", { bubbles: true }));
      select.dispatchEvent(new Event("change", { bubbles: true }));
      close();
      select.focus();
    };
    const paint = () => {
      items.forEach((item, index) => item.classList.toggle("active", index === active));
      items[active]?.scrollIntoView({ block: "nearest" });
    };
    const onPointer = (event: MouseEvent) => {
      if (event.target instanceof Node && menu.contains(event.target)) return;
      close();
    };
    const onKey = (event: KeyboardEvent) => {
      if (["Escape", "ArrowDown", "ArrowUp", "Enter", " "].includes(event.key)) event.stopPropagation();
      if (event.key === "Escape") {
        event.preventDefault();
        close();
        select.focus();
      } else if (event.key === "ArrowDown") {
        event.preventDefault();
        const next = options.findIndex((option, index) => index > active && !option.disabled);
        if (next >= 0) active = next;
        paint();
      } else if (event.key === "ArrowUp") {
        event.preventDefault();
        for (let index = active - 1; index >= 0; index -= 1) {
          if (!options[index].disabled) { active = index; break; }
        }
        paint();
      } else if (event.key === "Enter" || event.key === " ") {
        event.preventDefault();
        choose(active);
      }
    };
    for (const [index, option] of options.entries()) {
      const item = element("button", `context-action${index === active ? " active" : ""}`, option.text);
      item.type = "button";
      item.disabled = option.disabled;
      item.addEventListener("click", () => choose(index));
      menu.append(item);
      items.push(item);
    }
    document.body.append(menu);
    position();
    window.addEventListener("resize", position);
    document.addEventListener("scroll", onScroll, true);
    window.visualViewport?.addEventListener("resize", position);
    window.visualViewport?.addEventListener("scroll", position);
    observer = new MutationObserver(() => { if (!menu.isConnected || !select.isConnected) close(); });
    observer.observe(document.body, { childList: true, subtree: true });
    window.setTimeout(() => {
      if (!menu.isConnected) return;
      window.addEventListener("mousedown", onPointer, true);
      window.addEventListener("keydown", onKey, true);
    }, 0);
    paint();
  };
  select.addEventListener("mousedown", event => {
    if (event.button !== 0) return;
    event.preventDefault();
    open();
  });
  select.addEventListener("keydown", event => {
    if (event.key === " " || event.key === "Enter" || event.key === "ArrowDown") {
      event.preventDefault();
      open();
    }
  });
  return select;
}

/** Resolves when the layer has left the page, also if another dialog replaced it. */
export function trapModalFocus(layer: HTMLElement, dialog: HTMLElement, defaultFocus?: HTMLElement | null): Promise<void> {
  const app = document.querySelector<HTMLElement>("#app");
  app?.setAttribute("inert", "");
  const release = () => {
    if (!document.querySelector(".modal-layer")) app?.removeAttribute("inert");
    document.dispatchEvent(new Event("mountlet-modal-change"));
  };
  const removed = new Promise<void>(resolve => {
    const observer = new MutationObserver(() => {
      if (layer.isConnected) return;
      release();
      observer.disconnect();
      sizeObserver.disconnect();
      resolve();
    });
    observer.observe(document.body, { childList: true });
  });
  const sizeObserver = new ResizeObserver(() => document.dispatchEvent(new Event("mountlet-modal-change")));
  sizeObserver.observe(dialog);
  queueMicrotask(() => document.dispatchEvent(new Event("mountlet-modal-change")));
  const focusable = () => [...dialog.querySelectorAll<HTMLElement>(FOCUSABLE)].filter(item => !item.closest("[hidden], [inert]"));
  layer.addEventListener("keydown", event => {
    event.stopPropagation();
    if (event.defaultPrevented) return;
    if (event.key === "Escape") {
      event.preventDefault();
      const cancel = dialog.querySelector<HTMLButtonElement>("[data-dialog-cancel]")
        ?? [...dialog.querySelectorAll<HTMLButtonElement>(".dialog-actions button")].find(button => /^(cancel|close|no|later)$/i.test(button.textContent?.trim() ?? ""));
      if (cancel && !cancel.disabled) cancel.click(); else layer.remove();
      return;
    }
    if (event.key === "Enter" && !(event.target instanceof HTMLTextAreaElement) && !(event.target instanceof HTMLButtonElement)) {
      const confirm = dialog.querySelector<HTMLButtonElement>("[data-dialog-confirm], .dialog-actions .primary");
      if (confirm && !confirm.disabled) { event.preventDefault(); confirm.click(); }
      return;
    }
    if (event.key !== "Tab") return;
    const items = focusable();
    if (!items.length) return;
    const first = items[0];
    const last = items[items.length - 1];
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    }
  });
  layer.addEventListener("mousedown", event => {
    if (event.target !== layer || !layer.isConnected) return;
    const cancel = dialog.querySelector<HTMLButtonElement>("[data-dialog-cancel]")
      ?? [...dialog.querySelectorAll<HTMLButtonElement>(".dialog-actions button")].find(button => /^(cancel|close|no|later)$/i.test(button.textContent?.trim() ?? ""));
    if (cancel && !cancel.disabled) cancel.click(); else layer.remove();
  });
  window.focus();
  queueMicrotask(() => (defaultFocus && dialog.contains(defaultFocus) ? defaultFocus : focusable()[0])?.focus());
  return removed;
}

export function closeOpenDialog(): void {
  document.querySelector(".modal-layer")?.remove();
}

/**
 * Makes a dialog with a title. The caller appends the content and `actions`, and `show`
 * puts it on the page. Escape and a click beside the dialog press its Close button.
 */
export function createDialog(className: string, title: string) {
  const layer = element("div", "modal-layer");
  const dialog = element("section", `modal-dialog ${className}`);
  dialog.setAttribute("role", "dialog");
  dialog.setAttribute("aria-modal", "true");
  dialog.append(element("h2", "", title));
  layer.append(dialog);
  return {
    layer, dialog,
    actions: element("div", "dialog-actions"),
    /** Resolves when the dialog has left the page. */
    show(focus: HTMLElement): Promise<void> { document.body.append(layer); return trapModalFocus(layer, dialog, focus); },
    close: () => layer.remove(),
  };
}

interface DialogOptions {
  title: string;
  message: string;
  confirmLabel?: string;
  cancelLabel?: string | null;
  input?: { value: string; selectBaseName?: boolean; password?: boolean; choices?: Array<{ value: string; label: string }> };
}

export function ownedDialog(options: DialogOptions): Promise<string | boolean> {
  document.querySelector(".owned-dialog-layer")?.remove();
  return new Promise(resolve => {
    const layer = element("div", "modal-layer owned-dialog-layer");
    const dialog = element("section", "modal-dialog owned-dialog");
    dialog.setAttribute("role", "dialog"); dialog.setAttribute("aria-modal", "true");
    dialog.append(element("h2", "", options.title), element("p", "dialog-message", options.message));
    let input: HTMLInputElement | HTMLSelectElement | null = null;
    const inputOptions = options.input;
    if (inputOptions) {
        if (inputOptions.choices?.length) {
        input = bindScaledSelect(document.createElement("select"));
        for (const choice of inputOptions.choices) input.add(new Option(choice.label, choice.value));
        if (inputOptions.value && !inputOptions.choices.some(choice => choice.value === inputOptions.value)) input.add(new Option(inputOptions.value, inputOptions.value));
      } else {
        input = document.createElement("input"); input.type = inputOptions.password ? "password" : "text";
      }
      input.value = inputOptions.value;
      dialog.append(input);
    }
    const actions = element("div", "dialog-actions");
    const confirm = element("button", "primary", options.confirmLabel ?? "OK");
    confirm.dataset.dialogConfirm = "true";
    const finish = (value: string | boolean) => { layer.remove(); resolve(value); };
    confirm.addEventListener("click", () => finish(input ? input.value : true));
    if (options.cancelLabel !== null) {
      const cancel = element("button", "", options.cancelLabel ?? "Cancel");
      cancel.dataset.dialogCancel = "true";
      cancel.addEventListener("click", () => finish(false)); actions.append(cancel);
    }
    actions.append(confirm); dialog.append(actions); layer.append(dialog); document.body.append(layer);
    layer.addEventListener("mousedown", event => { if (event.target === layer) finish(false); });
    const initial = input ?? (options.cancelLabel !== null ? actions.querySelector("button:not(.primary)") : confirm);
    // Replaced by another dialog: the question counts as canceled.
    void trapModalFocus(layer, dialog, initial as HTMLElement | null).then(() => resolve(false));
    if (input && inputOptions) {
      if (input instanceof HTMLInputElement && inputOptions.selectBaseName) {
        const dot = input.value.lastIndexOf("."); input.setSelectionRange(0, dot > 0 ? dot : input.value.length);
      } else if (input instanceof HTMLInputElement) input.select();
    }
  });
}

export async function showError(title: string, error: unknown): Promise<void> {
  const failure = describeRemoteFailure(error);
  if (failure.silent) return;
  await ownedDialog({ title, message: failure.message, confirmLabel: "Close", cancelLabel: null });
}

export async function confirmOwned(title: string, message: string, confirmLabel = "Yes"): Promise<boolean> {
  return await ownedDialog({ title, message, confirmLabel, cancelLabel: "No" }) === true;
}

export async function promptOwned(title: string, message: string, value: string, selectBaseName = false): Promise<string | null> {
  const result = await ownedDialog({ title, message, input: { value, selectBaseName } });
  return typeof result === "string" ? result : null;
}

export async function promptWizardOption(title: string, message: string, value: string, password: boolean, choices: Array<{ value: string; label: string }>): Promise<string | null> {
  const result = await ownedDialog({ title, message, input: { value, password, choices: choices.length ? choices : undefined }, confirmLabel: "Continue" });
  return typeof result === "string" ? result : null;
}
