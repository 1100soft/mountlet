// The drop-down list of a select field. The browser's own list does not follow the zoom of
// the app and can leave the window, so this one replaces it.

import { element } from "./dom.ts";

const MARGIN = 6;
let closeOpenList: (() => void) | null = null;

/** Below the field, or above it if there is more room, and always inside the window. */
function place(menu: HTMLElement, select: HTMLElement): void {
  const viewport = window.visualViewport;
  const left = (viewport?.offsetLeft ?? 0) + MARGIN;
  const top = (viewport?.offsetTop ?? 0) + MARGIN;
  const right = left + (viewport?.width ?? window.innerWidth) - 2 * MARGIN;
  const bottom = top + (viewport?.height ?? window.innerHeight) - 2 * MARGIN;
  const field = select.getBoundingClientRect();
  const below = Math.max(0, bottom - field.bottom);
  const above = Math.max(0, field.top - top);

  menu.style.minWidth = `${Math.min(Math.max(field.width, 120), Math.max(0, right - left))}px`;
  menu.style.maxHeight = "";
  const wanted = menu.getBoundingClientRect().height;
  const upwards = wanted > below && above > below;
  menu.style.maxHeight = `${Math.min(wanted, upwards ? above : below)}px`;

  const size = menu.getBoundingClientRect();
  menu.style.left = `${Math.max(left, Math.min(field.left, right - size.width))}px`;
  menu.style.top = `${Math.max(top, Math.min(upwards ? field.top - size.height : field.bottom, bottom - size.height))}px`;
}

function openList(select: HTMLSelectElement): void {
  closeOpenList?.();
  const menu = element("div", "select-menu context-menu");
  const options = [...select.options].filter(option => !option.hidden);
  let active = options.findIndex(option => option.index === select.selectedIndex && !option.disabled);
  if (active < 0) active = options.findIndex(option => !option.disabled);

  const listeners: Array<() => void> = [];
  const on = (target: EventTarget | null, type: string, handler: (event: Event) => void) => {
    target?.addEventListener(type, handler, true);
    listeners.push(() => target?.removeEventListener(type, handler, true));
  };
  const observer = new MutationObserver(() => { if (!menu.isConnected || !select.isConnected) close(); });
  const close = () => {
    for (const stop of listeners) stop();
    observer.disconnect();
    menu.remove();
    if (closeOpenList === close) closeOpenList = null;
  };
  closeOpenList = close;

  const choose = (index: number) => {
    const option = options[index];
    if (!option || option.disabled) return;
    select.selectedIndex = option.index;
    select.dispatchEvent(new Event("input", { bubbles: true }));
    select.dispatchEvent(new Event("change", { bubbles: true }));
    close();
    select.focus();
  };
  const items = options.map((option, index) => {
    const item = element("button", "context-action", option.text);
    item.type = "button";
    item.disabled = option.disabled;
    item.addEventListener("click", () => choose(index));
    return item;
  });
  const highlight = (index: number) => {
    if (index >= 0) active = index;
    items.forEach((item, at) => item.classList.toggle("active", at === active));
    items[active]?.scrollIntoView({ block: "nearest" });
  };
  const onKey = (event: KeyboardEvent) => {
    if (!["Escape", "ArrowDown", "ArrowUp", "Enter", " "].includes(event.key)) return;
    event.preventDefault();
    // The dialog around the field reacts to the same keys.
    event.stopPropagation();
    if (event.key === "Escape") { close(); select.focus(); }
    else if (event.key === "ArrowDown") highlight(options.findIndex((option, index) => index > active && !option.disabled));
    else if (event.key === "ArrowUp") highlight(options.map((option, index) => index < active && !option.disabled).lastIndexOf(true));
    else choose(active);
  };

  menu.append(...items);
  document.body.append(menu);
  const reposition = () => place(menu, select);
  reposition();
  highlight(active);
  observer.observe(document.body, { childList: true, subtree: true });

  const outside = (event: Event) => !(event.target instanceof Node && menu.contains(event.target));
  on(window, "resize", reposition);
  on(window.visualViewport, "resize", reposition);
  on(window.visualViewport, "scroll", reposition);
  on(document, "scroll", event => { if (outside(event)) reposition(); });
  // Not before the event that opened the list has ended, or it would close it again.
  window.setTimeout(() => {
    if (!menu.isConnected) return;
    on(window, "mousedown", event => { if (outside(event)) close(); });
    on(window, "keydown", event => onKey(event as KeyboardEvent));
  }, 0);
}

export function bindScaledSelect(select: HTMLSelectElement): HTMLSelectElement {
  const open = (event: Event) => {
    event.preventDefault();
    if (!select.disabled) openList(select);
  };
  select.addEventListener("mousedown", event => { if (event.button === 0) open(event); });
  select.addEventListener("keydown", event => { if ([" ", "Enter", "ArrowDown"].includes(event.key)) open(event); });
  return select;
}
