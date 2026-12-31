// Dragging files out of the window into another program.
//
// Inside the window this is a drag of the page. When the pointer leaves the window, the
// files are downloaded and the system takes over the drag.

import { startDrag } from "@crabnebula/tauri-plugin-drag";
import { dragPreviewIcon, materializeEntriesForDrag } from "./backend.ts";
import { showToast } from "./dom.ts";
import type { FileEntry } from "./model.ts";
import { describeRemoteFailure } from "./remote_auth.ts";

let entries: readonly FileEntry[] = [];
let systemDrag = false;

export function fileDragStarted(dragged: readonly FileEntry[]): void {
  entries = dragged;
  systemDrag = false;
}

/** The page's drag also ends when the system takes over, and then the files are still needed. */
export function fileDragEnded(): void {
  if (!systemDrag) entries = [];
}

async function dragOutside(): Promise<void> {
  if (systemDrag || !entries.length) return;
  systemDrag = true;
  const done = () => { entries = []; systemDrag = false; };
  try {
    const [paths, icon] = await Promise.all([materializeEntriesForDrag(entries), dragPreviewIcon()]);
    if (paths.length) await startDrag({ item: paths, icon, mode: "copy" }, done);
  } catch (error) {
    showToast(`Could not export dragged items: ${describeRemoteFailure(error).message}`);
  }
  done();
}

window.addEventListener("dragleave", event => {
  if (!entries.length || systemDrag) return;
  const leftWindow = event.clientX <= 0 || event.clientY <= 0
    || event.clientX >= window.innerWidth - 1 || event.clientY >= window.innerHeight - 1;
  if (leftWindow) void dragOutside();
});
