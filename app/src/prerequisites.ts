// The dialog that waits until rclone is installed.

import { checkPrerequisites, openExternal } from "./backend.ts";
import { closeOpenDialog, createDialog } from "./dialogs.ts";
import { element } from "./dom.ts";

type Prerequisites = Awaited<ReturnType<typeof checkPrerequisites>>;

const rcloneIsReady = (items: Prerequisites) => Boolean(items.find(item => item.key === "rclone")?.ready);

function prerequisiteRow(item: Prerequisites[number]): HTMLElement {
  const row = element("div", "settings-row");
  const detail = item.key === "rclone" ? item.detail : `Optional: ${item.detail}`;
  row.append(element("span", "settings-label", item.label), element("span", "", item.ready ? "Ready" : detail));
  if (!item.ready) {
    const help = element("button", "", "Installation instructions");
    help.type = "button";
    help.addEventListener("click", () => void openExternal(item.helpUrl));
    row.append(help);
  }
  return row;
}

/** Resolves to false if the user closes the dialog and rclone is still missing. */
export async function ensurePrerequisites(): Promise<boolean> {
  const items = await checkPrerequisites();
  if (rcloneIsReady(items)) return true;
  closeOpenDialog();
  const { dialog, actions, show, close } = createDialog("", "Prepare Mountlet");
  const rows = element("div", "prerequisite-rows");
  const showItems = (current: Prerequisites) => rows.replaceChildren(...current.map(prerequisiteRow));
  const recheck = element("button", "", "Check again");
  const closeButton = element("button", "primary", "Close");
  actions.append(recheck, closeButton);
  dialog.append(
    element("p", "add-remote-help", "Mountlet needs rclone to access cloud storage. Filesystem mount support is optional and only needed for native folders."),
    rows, actions,
  );
  let ready = false;
  const refresh = async () => {
    const current = await checkPrerequisites();
    showItems(current);
    if (rcloneIsReady(current)) { ready = true; close(); }
  };
  recheck.addEventListener("click", () => void refresh());
  closeButton.addEventListener("click", close);
  showItems(items);
  const timer = window.setInterval(() => void refresh(), 1000);
  await show(closeButton);
  window.clearInterval(timer);
  return ready;
}
