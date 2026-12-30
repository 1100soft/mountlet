// Notices from the Mountlet server: the list, a single notice, the mark on the toolbar
// button, and the regular check for new ones.
//
// Notices are optional. A failure here must never delay or interrupt the app.

import { deleteNotification, markNotificationSeen, markNotificationsSeen, notificationHistory, openExternal, pollNotifications, showDesktopNotification } from "./backend.ts";
import { createDialog } from "./dialogs.ts";
import { element } from "./dom.ts";
import { actionIcon } from "./icons.ts";
import type { Notice } from "./model.ts";
import { isBrowserWindow, settingsState } from "./settings_state.ts";

function sentAt(notice: Notice): string {
  if (!notice.updatedAt) return "Date unavailable";
  const date = new Date(notice.updatedAt);
  if (Number.isNaN(date.getTime())) return "Date unavailable";
  const parts = new Intl.DateTimeFormat(undefined, {
    year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", hour12: false,
  }).formatToParts(date).reduce<Record<string, string>>((values, part) => { values[part.type] = part.value; return values; }, {});
  return `Sent ${parts.year}-${parts.month}-${parts.day} ${parts.hour}:${parts.minute}`;
}

const levelClass = (notice: Notice) => `level-${notice.level}${notice.critical ? " critical" : ""}`;

/** Resolves when the user has closed the notice, which marks it as seen. */
function showNotice(notice: Notice): Promise<void> {
  return new Promise(resolve => {
    const { layer, dialog, actions, show, close } = createDialog(`notice-detail ${levelClass(notice)}`, notice.title);
    const dismiss = async () => {
      close();
      await markNotificationSeen(notice.key);
      void refreshNoticeIndicator();
      resolve();
    };
    if (notice.url) {
      const open = element("button", "", "Open link");
      open.type = "button";
      open.addEventListener("click", () => void openExternal(notice.url));
      actions.append(open);
    }
    const done = element("button", "primary", "OK");
    done.type = "button";
    done.addEventListener("click", () => void dismiss());
    actions.append(done);
    layer.addEventListener("keydown", event => {
      if (event.key === "Escape" || (event.key === "Enter" && event.target === dialog)) { event.preventDefault(); void dismiss(); }
    });
    dialog.append(element("p", "notification-date", sentAt(notice)), element("p", "notification-detail-message", notice.message), actions);
    show(done);
  });
}

function noticeCard(notice: Notice, deleted: () => Promise<void>): HTMLElement {
  const card = element("article", `notification-card ${levelClass(notice)}${notice.seen ? " seen" : " unseen"}`);
  card.tabIndex = 0;
  card.setAttribute("role", "button");
  const open = () => void showNotice(notice);
  card.addEventListener("click", open);
  card.addEventListener("keydown", event => {
    if (event.key === "Enter" || event.key === " ") { event.preventDefault(); open(); }
  });
  const remove = actionIcon("", "Delete");
  remove.classList.add("notification-delete");
  remove.disabled = !notice.deletable;
  remove.title = notice.deletable ? "Delete notification" : "Critical notifications cannot be deleted.";
  remove.addEventListener("click", async event => {
    event.stopPropagation();
    if (await deleteNotification(notice.key)) await deleted();
  });
  card.append(
    element("div", "notification-title", notice.title),
    element("div", "notification-date", sentAt(notice)),
    element("p", "notification-message", notice.message),
    remove,
  );
  return card;
}

export async function showNotices(): Promise<void> {
  try { await pollNotifications(); } catch { /* Keep locally stored history available offline. */ }
  const { dialog, actions, show, close } = createDialog("notification-dialog", "Notifications");
  const list = element("div", "notification-list");
  const renderNotices = async () => {
    const notices = await notificationHistory();
    if (!notices.length) { list.replaceChildren(element("p", "notification-empty", "No notifications")); return; }
    list.replaceChildren(...notices.map(notice => noticeCard(notice, async () => {
      await renderNotices();
      await refreshNoticeIndicator();
    })));
    await markNotificationsSeen(notices.map(notice => notice.key));
    void refreshNoticeIndicator();
  };
  const viewAll = element("button", "", "View all");
  viewAll.type = "button";
  viewAll.addEventListener("click", () => void openExternal("https://mountlet.app/#notifications"));
  const done = element("button", "primary", "Close");
  done.type = "button";
  done.addEventListener("click", close);
  actions.append(viewAll, done);
  dialog.append(list, actions);
  show(done);
  await renderNotices();
}

/** Shows on the toolbar button whether there are unread notices. */
export async function refreshNoticeIndicator(): Promise<void> {
  const button = document.querySelector<HTMLButtonElement>(".notification-button");
  if (!button) return;
  const unseen = (await notificationHistory()).filter(notice => !notice.seen).length;
  button.classList.toggle("has-notice", unseen > 0);
  button.title = unseen ? `Notifications (${unseen} unread)` : "Notifications";
  button.setAttribute("aria-label", button.title);
}

let checkTimer = 0;
let checking = false;

export function scheduleNoticeCheck(delay: number): void {
  window.clearTimeout(checkTimer);
  checkTimer = window.setTimeout(checkNotices, delay);
}

async function checkNotices(): Promise<void> {
  if (isBrowserWindow || checking) return;
  checking = true;
  try {
    for (const notice of await pollNotifications()) {
      const display = notice.level === "important"
        ? settingsState.saved?.noticeImportantDisplay
        : settingsState.saved?.noticeInfoDisplay;
      if (notice.critical || display === "dialog") await showNotice(notice);
      else if (display === "off") await markNotificationSeen(notice.key);
      else if (display === "tray") {
        await showDesktopNotification(notice.title, notice.message);
        await markNotificationSeen(notice.key);
      }
    }
    await refreshNoticeIndicator();
  } catch { /* The next check tries again. */ }
  finally { checking = false; }
  const seconds = settingsState.saved?.noticeCheckInterval ?? 14400;
  if (seconds > 0) scheduleNoticeCheck(Math.max(60, seconds) * 1000);
}
