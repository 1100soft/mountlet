// The menu at the pointer, also used for the menu bar.

import { element } from "./dom.ts";
import { suppressRemoteHover } from "./remote_hover.ts";

export interface ContextAction { label?: string; enabled?: boolean; run?: () => void; separator?: boolean; children?: ContextAction[] }

export function dismissContextMenu(): void {
  document.querySelectorAll(".context-menu").forEach(menu => menu.remove());
}

export function showContextMenu(event: MouseEvent, actions: ContextAction[]): void {
  event.preventDefault();
  event.stopPropagation();
  dismissContextMenu();
  const menu = element("div", "context-menu");
  menu.setAttribute("role", "menu");
  const appendActions = (target: HTMLElement, items: ContextAction[]) => {
    for (const action of items) {
      if (action.separator) { target.append(element("hr")); continue; }
      const item = element("div", `context-item${action.children?.length ? " has-children" : ""}`);
      const button = element("button", "context-action", action.label || "");
      button.type = "button"; button.disabled = action.enabled === false; button.setAttribute("role", "menuitem");
      if (action.children?.length) {
        button.append(element("span", "context-cascade", "›"));
        const child = element("div", "context-submenu"); child.setAttribute("role", "menu"); appendActions(child, action.children); item.append(button, child);
      } else {
        button.addEventListener("click", () => { suppressRemoteHover(); dismissContextMenu(); action.run?.(); }); item.append(button);
      }
      target.append(item);
    }
  };
  appendActions(menu, actions);
  document.body.append(menu);
  const width = menu.offsetWidth;
  const height = menu.offsetHeight;
  menu.style.left = `${Math.max(0, Math.min(event.clientX, innerWidth - width))}px`;
  menu.style.top = `${Math.max(0, Math.min(event.clientY, innerHeight - height))}px`;
  menu.classList.toggle("open-left", event.clientX + width * 2 > innerWidth);
  (menu.querySelector("button:not(:disabled)") as HTMLButtonElement | null)?.focus({ preventScroll: true });
  const dismiss = (dismissEvent: Event) => {
    if (!(dismissEvent.target as Element | null)?.closest?.(".context-menu")) dismissContextMenu();
  };
  queueMicrotask(() => document.addEventListener("mousedown", dismiss, { once: true }));
}

window.addEventListener("blur", dismissContextMenu);
document.addEventListener("visibilitychange", () => { if (document.hidden) dismissContextMenu(); });
