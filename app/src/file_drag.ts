// Dragging files out of the window into another program, and from another program into it.
//
// Inside the window, a drag out is a drag of the page. When the pointer leaves the window, the
// files are downloaded and the system takes over the drag.

import { startDrag } from "@crabnebula/tauri-plugin-drag";
import { dragPreviewIcon, invalidateFolder, materializeEntriesForDrag, uploadLocalPaths, type NativeFileDrop } from "./backend.ts";
import { rememberedFolderPath } from "./browser_memory.ts";
import { refreshFolder } from "./browser_navigation.ts";
import { browserState, isShown } from "./browser_state.ts";
import { confirmOwned, showError } from "./dialogs.ts";
import { showToast } from "./dom.ts";
import type { FileEntry } from "./model.ts";
import { describeRemoteFailure } from "./remote_auth.ts";
import { chosenService, remoteById } from "./remote_state.ts";
import { askAboutSameNames } from "./same_names.ts";
import { preferences } from "./settings_state.ts";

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

/** The files go to the folder or remote under the pointer, otherwise to the shown folder. */
export async function uploadDroppedFiles({ paths, clientX, clientY }: NativeFileDrop): Promise<void> {
  if (!paths.length || !browserState.remoteId || !preferences.integratedFileEdits) return;
  const target = document.elementFromPoint(clientX, clientY);
  const card = remoteById(target?.closest<HTMLElement>(".remote-card")?.dataset.remoteId);
  const row = target?.closest<HTMLElement>(".file-row[data-entry-directory=true]");
  const remote = card ? chosenService(card) : remoteById(browserState.remoteId);
  if (!remote) return;
  const folder = row?.dataset.entryPath || (card ? rememberedFolderPath(remote.id) : browserState.path);
  const question = `Upload ${paths.length} local item${paths.length === 1 ? "" : "s"} to ${remote.name}${folder ? `/${folder}` : ""}?`;
  if (!await confirmOwned("Upload local items?", question, "Upload")) return;
  try {
    if (!await askAboutSameNames(remote.id, folder, sameName => uploadLocalPaths(remote.id, folder, paths, sameName))) return;
    if (isShown(remote.id, folder)) await refreshFolder();
    else await invalidateFolder(remote.id, folder);
  } catch (error) { await showError("Upload files", error); }
}
