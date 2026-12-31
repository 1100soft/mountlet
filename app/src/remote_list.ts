// The cards of the remotes: drawing, order, and what a card does.

import { openMountedFolder, openRemoteWeb, reorderRemotes } from "./backend.ts";
import { selectRemote } from "./browser_navigation.ts";
import { showContextMenu } from "./context_menu.ts";
import { element } from "./dom.ts";
import { focusRemoteList } from "./focus.ts";
import { sameRemoteCard } from "./google_remotes.ts";
import { providerIcon } from "./icons.ts";
import { licenseLocked } from "./license_state.ts";
import { formatBytes, type Remote } from "./model.ts";
import { canSignIn } from "./remote_auth.ts";
import { hoverSelects, suppressRemoteHover } from "./remote_hover.ts";
import { changeRemoteMount } from "./remote_mount.ts";
import { showRemoteConfig } from "./remote_settings.ts";
import { signInFromMenu } from "./remote_sign_in.ts";
import { cardServices, chosenService, isOnCard, remoteById, remoteState, visibleRemotes } from "./remote_state.ts";
import { renderSearchResults } from "./search.ts";
import { scheduleNativeLayout } from "./window_size.ts";

let draggedRemote = "";
/** The list gives the focus back to a card, which is not a choice of the user. */
let restoringFocus = false;

const orderIsManual = () => remoteState.sortMode === "manual" && !remoteState.sortReverse;

export function remoteCardElement(remoteId: string): HTMLElement | null {
  return document.querySelector<HTMLElement>(`.remote-card[data-remote-id="${CSS.escape(remoteId)}"]`);
}

/** The card of the active remote. */
export function activeCard(): HTMLElement | null {
  return remoteCardElement(visibleRemotes().find(remote => isOnCard(remote, remoteState.active))?.id ?? remoteState.active);
}

/** Draws all cards anew. If a card had the focus, the active one gets it. */
export function renderRemoteList(): void {
  const list = document.querySelector<HTMLDivElement>("#remote-list");
  if (!list) return;
  const hadFocus = list.contains(document.activeElement);
  list.replaceChildren(...visibleRemotes().map(remoteCard));
  if (!hadFocus) return;
  restoringFocus = true;
  activeCard()?.focus({ preventScroll: true });
  restoringFocus = false;
}

/** Marks the active and the previewed card without replacing them. */
export function updateRemoteCards(): void {
  document.querySelectorAll<HTMLElement>(".remote-card").forEach(updateRemoteCardState);
}

function updateRemoteCardState(card: HTMLElement): void {
  const representative = remoteById(card.dataset.remoteId);
  const active = isOnCard(representative, remoteState.active);
  const previewing = !active && isOnCard(representative, remoteState.target);
  card.classList.toggle("selected", active);
  card.classList.toggle("previewing", previewing);
  card.setAttribute("aria-current", String(active));
  if (previewing) card.setAttribute("aria-description", "Previewing files without changing the active remote.");
  else card.removeAttribute("aria-description");
}

function usage(remote: Remote): HTMLElement {
  const box = element("div", "usage");
  const line = element("span", "usage-line");
  if (remote.usedBytes == null || remote.totalBytes == null) {
    const info = element("span", "usage-info", "ⓘ");
    info.title = "This provider does not expose storage usage information.";
    line.append(info);
    box.append(line);
    return box;
  }
  const meter = element("div", "usage-meter");
  const fill = element("span", "usage-fill");
  fill.style.width = `${Math.min(1, remote.usedBytes / remote.totalBytes) * 100}%`;
  meter.append(fill);
  line.append(element("span", "usage-text", `${formatBytes(remote.usedBytes)}/${formatBytes(remote.totalBytes)}`));
  box.append(meter, line);
  return box;
}

function mountState(remote: Remote): HTMLElement {
  const working = remoteState.pendingMounts.has(remote.id);
  const error = remoteState.errors.get(remote.id);
  const state = element("img", `mount-state${remote.mounted ? " mounted" : ""}${working ? " working" : ""}${error === undefined ? "" : " error"} row-control`);
  state.src = remote.mounted ? "/assets/status-mounted.svg" : "/assets/status-cloud.svg";
  state.alt = working ? "Working" : error !== undefined ? "Error" : remote.mounted ? "Mounted" : "Cloud only";
  const name = `${remote.name} (${remote.providerLabel})`;
  state.title = error ?? (working ? `${name} is working…`
    : remote.mounted ? `${name} is mounted. Click to open in the system file manager.` : `${name} is available in the cloud.`);
  if (remote.mounted) state.addEventListener("click", event => { event.stopPropagation(); void openMountedFolder(remote.id, ""); });
  return state;
}

function webIcon(remote: Remote): HTMLElement {
  const icon = providerIcon(remote.provider, remote.providerLabel);
  icon.classList.add("row-control");
  icon.title = `Open ${remote.providerLabel} in web`;
  icon.addEventListener("mousedown", event => event.preventDefault());
  icon.addEventListener("click", event => { event.stopPropagation(); void openRemoteWeb(remote.id); });
  return icon;
}

function remoteCard(representative: Remote): HTMLElement {
  const remote = chosenService(representative);
  const services = cardServices(remote);
  const card = element("button", "remote-card");
  card.type = "button";
  card.disabled = licenseLocked();
  card.dataset.remoteId = representative.id;
  updateRemoteCardState(card);
  const title = element("span", "remote-title-group");
  title.append(...services.map(webIcon), element("span", "remote-name", representative.name));
  card.append(mountState(remote), title, usage(services.find(service => service.provider === "drive") ?? remote));
  card.title = `Double-click to configure ${remote.name} (${remote.providerLabel}). Drag to move this remote.`;
  card.addEventListener("dblclick", event => {
    if (!(event.target as HTMLElement).closest(".row-control")) void showRemoteConfig(remote);
  });
  card.addEventListener("contextmenu", event => {
    void selectRemote(remote.id);
    const cards = visibleRemotes();
    const index = cards.findIndex(candidate => sameRemoteCard(candidate, remote));
    showContextMenu(event, [
      { label: remote.mounted ? "Unmount" : "Mount", run: () => void changeRemoteMount(remote.id) },
      { label: "Open in file manager", enabled: remote.mounted, run: () => void openMountedFolder(remote.id, "") },
      { label: "Open in web", run: () => void openRemoteWeb(remote.id) },
      { separator: true },
      { label: "Config", run: () => void showRemoteConfig(remote) },
      { label: "Move up", enabled: orderIsManual() && index > 0, run: () => moveSelectedRemote(-1) },
      { label: "Move down", enabled: orderIsManual() && index >= 0 && index < cards.length - 1, run: () => moveSelectedRemote(1) },
      { separator: true },
      ...(canSignIn(remote.provider) ? [{ label: "Reauthenticate", run: () => void signInFromMenu(remote.id) }] : []),
    ]);
  });
  card.addEventListener("pointerenter", () => {
    if (hoverSelects() && remote.id !== remoteState.target) void selectRemote(remote.id, true);
  });
  card.addEventListener("click", () => void selectRemote(remote.id));
  card.addEventListener("focus", () => { if (!restoringFocus) void selectRemote(remote.id); });
  makeDraggable(card, remote);
  return card;
}

function makeDraggable(card: HTMLElement, remote: Remote): void {
  card.draggable = orderIsManual();
  card.addEventListener("dragstart", event => {
    draggedRemote = remote.id;
    if (!event.dataTransfer) return;
    event.dataTransfer.setData("text/plain", remote.id);
    event.dataTransfer.effectAllowed = "move";
  });
  card.addEventListener("dragover", event => {
    if (!draggedRemote || draggedRemote === remote.id) return;
    event.preventDefault();
    card.classList.add("drop-target");
    card.title = `Move ${remoteById(draggedRemote)?.name ?? "remote"} here`;
  });
  card.addEventListener("dragleave", () => card.classList.remove("drop-target"));
  card.addEventListener("drop", event => {
    event.preventDefault();
    card.classList.remove("drop-target");
    const source = draggedRemote || event.dataTransfer?.getData("text/plain") || "";
    draggedRemote = "";
    const cards = visibleRemotes();
    moveCard(cards.findIndex(candidate => isOnCard(candidate, source)), cards.findIndex(candidate => sameRemoteCard(candidate, remote)));
  });
  card.addEventListener("dragend", () => { draggedRemote = ""; card.classList.remove("drop-target"); });
}

/** Changes the order of the list for good. */
function setOrder(remotes: readonly Remote[]): void {
  remoteState.all = remotes;
  const order = remotes.map(remote => remote.id);
  localStorage.setItem("mountlet-remote-order", JSON.stringify(order));
  void reorderRemotes(order);
  renderRemoteList();
}

function moveCard(from: number, to: number): boolean {
  if (from < 0 || to < 0 || from === to) return false;
  const cards = [...visibleRemotes()];
  const [moved] = cards.splice(from, 1);
  cards.splice(to, 0, moved);
  setOrder(cards.flatMap(cardServices));
  scheduleNativeLayout(0);
  return true;
}

export function moveSelectedRemote(delta: number): void {
  if (!orderIsManual()) return;
  const cards = visibleRemotes();
  const from = cards.findIndex(remote => isOnCard(remote, remoteState.active));
  if (!moveCard(from, Math.min(cards.length - 1, Math.max(0, from + delta)))) return;
  renderSearchResults("global");
  focusRemoteList();
}

/** Chooses the card above or below the active one. */
export function selectAdjacentRemote(delta: number): void {
  suppressRemoteHover();
  const visible = visibleRemotes();
  if (!visible.length) return;
  const current = visible.findIndex(remote => isOnCard(remote, remoteState.active));
  const index = Math.min(visible.length - 1, Math.max(0, (current < 0 ? 0 : current) + delta));
  const card = remoteCardElement(visible[index].id);
  card?.focus({ preventScroll: true });
  card?.scrollIntoView({ block: "nearest" });
}

export const SORT_ORDERS = [
  ["registration", "Registration time"], ["name", "Name"], ["provider", "Provider"],
  ["size", "Total size, largest first"], ["used", "Used space, largest first"], ["remaining", "Remaining space, lowest first"],
] as const;
export type SortOrder = typeof SORT_ORDERS[number][0];

/** Resolves to false if the sizes that this order needs are not known yet. */
export function sortRemotes(order: SortOrder): boolean {
  if (["size", "used", "remaining"].includes(order) && remoteState.all.some(remote => remote.usedBytes == null || remote.totalBytes == null)) return false;
  const byName = (left: Remote, right: Remote) => left.name.localeCompare(right.name);
  const total = (remote: Remote) => remote.totalBytes ?? 0;
  const used = (remote: Remote) => remote.usedBytes ?? 0;
  const ranks = new Map(remoteState.registrationOrder.map((id, index) => [id, index]));
  const rank = (remote: Remote) => ranks.get(remote.id) ?? Number.MAX_SAFE_INTEGER;
  const compare: Record<SortOrder, (left: Remote, right: Remote) => number> = {
    registration: (left, right) => rank(left) - rank(right),
    name: byName,
    provider: (left, right) => left.providerLabel.localeCompare(right.providerLabel) || byName(left, right),
    size: (left, right) => total(right) - total(left),
    used: (left, right) => used(right) - used(left),
    remaining: (left, right) => (total(left) - used(left)) - (total(right) - used(right)),
  };
  makeOrderManual([...remoteState.all].sort(compare[order]));
  return true;
}

export function reverseRemotes(): void {
  makeOrderManual([...remoteState.all].reverse());
}

/** After sorting once, the user can move single remotes again. */
function makeOrderManual(remotes: readonly Remote[]): void {
  remoteState.sortMode = "manual";
  remoteState.sortReverse = false;
  setOrder(remotes);
}
