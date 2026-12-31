// What the user does with the selected files and the shown folder.
//
// An action keeps to the folder in which it started: the user may open another folder
// before it has finished.

import { clearResolvedCache, createRemoteFile, createRemoteFolder, deleteRemoteEntry, invalidateFolder, makeRemoteEntryOffline, openMountedFolder, openRemoteEntry, removeRemoteEntryOffline, renameRemoteEntry, transferRemoteEntries, type EntryToTransfer } from "./backend.ts";
import { loadSnapshot, navigate, refreshFolder } from "./browser_navigation.ts";
import { fileList, renderBrowserOnly, setBrowserProblem } from "./browser_pane.ts";
import { browserState, forgetFolder, isShown, rememberFolder, shownRemote } from "./browser_state.ts";
import type { ContextAction } from "./context_menu.ts";
import { confirmOwned, promptOwned, showError } from "./dialogs.ts";
import { showToast } from "./dom.ts";
import { parentPath, type FileEntry } from "./model.ts";
import { settleOfflineEdits } from "./offline_files.ts";
import { remoteById } from "./remote_state.ts";
import { askAboutSameNames } from "./same_names.ts";
import { searchIsActive, searchState } from "./search_state.ts";
import { preferences } from "./settings_state.ts";

interface Place { remoteId: string; path: string }

const shownPlace = (): Place => ({ remoteId: browserState.remoteId, path: browserState.path });
const inFolder = (folder: string, name: string) => [folder, name].filter(Boolean).join("/");
const selectedEntries = (): FileEntry[] => fileList?.selectedEntries() ?? [];

/** Runs an operation that changes files, and then loads the folder again. */
async function changeFolder(operation: () => Promise<void>, place = shownPlace()): Promise<void> {
  browserState.error = "";
  try {
    await operation();
    await invalidateFolder(place.remoteId, place.path);
    forgetFolder(place.remoteId, place.path);
    if (!isShown(place.remoteId, place.path)) return;
    await loadSnapshot();
  } catch (error) {
    if (!isShown(place.remoteId, place.path)) { await showError(`${remoteById(place.remoteId)?.name ?? place.remoteId}: file operation`, error); return; }
    setBrowserProblem(error);
  }
  renderBrowserOnly();
}

const eachSelected = (applies: (entry: FileEntry) => boolean, action: (entry: FileEntry) => Promise<unknown>) => () => {
  const entries = selectedEntries().filter(applies);
  if (entries.length) void changeFolder(async () => { for (const entry of entries) await action(entry); });
};

const isOffline = (entry: FileEntry) => entry.cache.offline;
/** Downloaded to open it, but not kept for offline use. */
const isOnlyCached = (entry: FileEntry) => entry.cache.cached && !entry.cache.offline;

const saveOffline = eachSelected(() => true, entry => makeRemoteEntryOffline(entry.remoteId, entry.path, entry.isDir));
const removeOfflineCopy = () => {
  const entries = selectedEntries().filter(isOffline);
  if (entries.length) void changeFolder(async () => {
    // Everything that is selected is in one remote.
    if (!await settleOfflineEdits(entries[0].remoteId, entries.map(entry => entry.path))) return;
    for (const entry of entries) await removeRemoteEntryOffline(entry.remoteId, entry.path);
  });
};
const clearCachedCopy = eachSelected(isOnlyCached, entry => clearResolvedCache(entry.remoteId, entry.path));

/** Wraps an action that changes files in the cloud. The user can turn those off. */
const edit = (action: () => void) => () => {
  if (preferences.integratedFileEdits) action();
  else showToast("Integrated file edits are disabled. Enable them in App settings, or use the system file manager.");
};

const CLIPBOARD_KEY = "mountlet-file-clipboard";
interface FileClipboard { entries: EntryToTransfer[]; move: boolean }

function fileClipboard(): FileClipboard | null {
  try { return JSON.parse(localStorage.getItem(CLIPBOARD_KEY) || "null") as FileClipboard | null; }
  catch { return null; }
}

function rememberFiles(move: boolean): void {
  const entries = selectedEntries().map(({ remoteId, path, isDir }) => ({ remoteId, path, isDir }));
  if (!entries.length) return;
  localStorage.setItem(CLIPBOARD_KEY, JSON.stringify({ entries, move } satisfies FileClipboard));
  updateFileActionButtons();
}

export const copyFiles = edit(() => rememberFiles(false));
export const cutFiles = edit(() => rememberFiles(true));

export const pasteFiles = edit(() => {
  const clipboard = fileClipboard();
  if (!clipboard) return;
  const place = shownPlace();
  void changeFolder(async () => {
    const pasted = await askAboutSameNames(place.remoteId, place.path, sameName =>
      transferRemoteEntries(place.remoteId, place.path, clipboard.entries, clipboard.move, sameName));
    if (pasted && clipboard.move) localStorage.removeItem(CLIPBOARD_KEY);
  }, place);
});

export const deleteFiles = edit(async () => {
  const entries = selectedEntries();
  if (!entries.length) return;
  const place = shownPlace();
  const description = entries.length === 1 ? entries[0].name : `${entries.length} selected items`;
  const folders = place.path.trim().split("/").filter(Boolean);
  const inAlbum = shownRemote()?.provider === "gphotos" && folders.length >= 2 && folders[0].toLowerCase() === "album";
  const message = inAlbum
    ? `Remove ${description} from this album?\n\nThe media remains in your Google Photos library.`
    : `Delete ${description}?`;
  if (!await confirmOwned("Delete item?", message, "Delete")) return;
  await changeFolder(async () => { for (const entry of entries) await deleteRemoteEntry(entry.remoteId, entry.path, entry.isDir); }, place);
});

export const renameFile = edit(() => fileList?.renameCurrent());

const isValidName = (name: string | undefined): name is string => Boolean(name) && !name!.includes("/") && name !== "." && name !== "..";

export const makeFolder = edit(async () => {
  const place = shownPlace();
  const name = (await promptOwned("New folder", "Folder name", "New folder"))?.trim();
  if (isValidName(name)) await changeFolder(() => createRemoteFolder(place.remoteId, inFolder(place.path, name)), place);
});

/** rclone would replace the other item without asking. */
async function refuseTakenName(title: string, name: string, renamed?: FileEntry): Promise<boolean> {
  const taken = browserState.snapshot?.entries.some(entry => entry.path !== renamed?.path && entry.name.toLocaleLowerCase() === name.toLocaleLowerCase());
  if (taken) await showError(title, `An item named ${name} already exists in this folder.`);
  return Boolean(taken);
}

async function makeFile(suggestedName: string, contents: string): Promise<void> {
  const place = shownPlace();
  const name = (await promptOwned("New file", "File name", suggestedName))?.trim();
  if (!isValidName(name) || await refuseTakenName("New file", name)) return;
  await changeFolder(() => createRemoteFile(place.remoteId, inFolder(place.path, name), contents), place);
}

/** Resolves to false if the file keeps its name because another one has it. */
export async function rename(entry: FileEntry, name: string): Promise<boolean> {
  if (await refuseTakenName("Rename", name, entry)) return false;
  await changeFolder(() => renameRemoteEntry(entry.remoteId, entry.path, name), { remoteId: entry.remoteId, path: parentPath(entry.path) });
  return true;
}

export async function openEntry(entry: FileEntry): Promise<void> {
  if (entry.isDir) { await navigate(entry.path); return; }
  if (searchIsActive("remote")) {
    localStorage.setItem(`mountlet-selection:${entry.remoteId}:${parentPath(entry.path)}`, entry.path);
    searchState.remote.query = "";
    searchState.remote.results = [];
    localStorage.removeItem("mountlet-browser-query");
    await navigate(parentPath(entry.path));
    return;
  }
  const place = shownPlace();
  browserState.loading = true;
  browserState.error = "";
  renderBrowserOnly();
  try {
    await openRemoteEntry(entry.remoteId, entry.path);
    if (browserState.snapshot && isShown(place.remoteId, place.path)) {
      browserState.snapshot = {
        ...browserState.snapshot,
        entries: browserState.snapshot.entries.map(item => item.path === entry.path ? { ...item, cache: { ...item.cache, cached: true } } : item),
      };
      rememberFolder(browserState.snapshot);
    }
  } catch (error) {
    if (isShown(place.remoteId, place.path)) setBrowserProblem(error);
    else await showError(`Open ${entry.name}`, error);
  }
  if (!isShown(place.remoteId, place.path)) return;
  browserState.loading = false;
  renderBrowserOnly();
}

export async function dropEntries(payload: string, destinationPath: string, move: boolean): Promise<void> {
  const { remoteId } = browserState;
  if (!preferences.integratedFileEdits || !remoteId) return;
  let entries: EntryToTransfer[];
  try { entries = JSON.parse(payload); } catch { return; }
  // A folder cannot go into itself.
  const usable = entries.filter(entry => entry.path && !(entry.remoteId === remoteId && (destinationPath === entry.path || destinationPath.startsWith(`${entry.path}/`))));
  if (!usable.length) return;
  try {
    const dropped = await askAboutSameNames(remoteId, destinationPath, sameName =>
      transferRemoteEntries(remoteId, destinationPath, usable, move, sameName));
    if (dropped) await refreshFolder();
  } catch (error) { await showError(move ? "Move files" : "Copy files", error); }
}

/** Google Photos lets a program remove only media that is in an album. */
function canMutateEntries(entries: readonly FileEntry[]): boolean {
  const remote = shownRemote();
  if (!remote || !entries.length) return false;
  if (remote.provider !== "gphotos") return true;
  return entries.every(entry => {
    const parts = entry.path.split("/").filter(Boolean);
    return !entry.isDir && parts.length >= 3 && parts[0].toLocaleLowerCase() === "album";
  });
}

/** The buttons above the list. Their names also choose the icon. */
export const FILE_BUTTONS: ReadonlyArray<readonly [symbol: string, name: string, action: () => void]> = [
  ["▣", "Copy", copyFiles], ["✂", "Cut", cutFiles], ["▤", "Paste", pasteFiles], ["⌫", "Delete", deleteFiles],
  ["⇊", "Save offline", saveOffline], ["⌫", "Remove offline copies", removeOfflineCopy], ["⌫", "Clear resolved cache", clearCachedCopy],
];

/** Enables the buttons that apply to the selection, and says why the others do not. */
export function updateFileActionButtons(): void {
  const actions = document.querySelector(".file-actions");
  if (!actions) return;
  const selected = selectedEntries();
  const hasSelection = selected.length > 0;
  const edits = preferences.integratedFileEdits;
  const editReason = !hasSelection ? "Select files or folders first" : edits ? "" : "Enable integrated file edits in App settings first";
  const destructive = hasSelection && edits && canMutateEntries(selected);
  const clipboard = fileClipboard();
  const set = (name: string, enabled: boolean, title: string) => {
    const button = actions.querySelector<HTMLButtonElement>(`button[data-action="${CSS.escape(name)}"]`);
    if (!button) return;
    button.disabled = !enabled;
    button.title = title;
  };
  set("Copy", hasSelection && edits, editReason || "Copy selected items");
  set("Cut", destructive, editReason || (destructive ? "Cut selected items" : "Google Photos media cannot be moved from this view"));
  set("Delete", destructive, editReason || (destructive ? "Delete selected items" : "Google Photos can remove media only from albums created through rclone"));
  set("Paste", Boolean(edits && clipboard), !edits ? "Enable integrated file edits in App settings first" : clipboard ? "Paste into this folder" : "Copy or cut files first");
  const allOffline = hasSelection && selected.every(isOffline);
  set("Save offline", hasSelection && !allOffline, !hasSelection ? "Select files or folders to make them available offline" : allOffline ? "Already available offline" : "Save a local snapshot");
  const hasOffline = selected.some(isOffline);
  set("Remove offline copies", hasOffline, hasOffline ? "Remove offline copies for selected items" : "Select offline files or folders first");
  const hasCache = selected.some(isOnlyCached);
  set("Clear resolved cache", hasCache, hasCache ? "Clear resolved cache for selected items" : "Select temporarily cached items first");
}

const NEW_FILE_TYPES = [
  { label: "Text file", name: "New file.txt", contents: "" },
  { label: "Markdown file", name: "New file.md", contents: "# New document\n" },
  { label: "JSON file", name: "New file.json", contents: "{}\n" },
  { label: "CSV file", name: "New file.csv", contents: "" },
  { label: "HTML file", name: "New file.html", contents: "<!doctype html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"utf-8\">\n  <title>New document</title>\n</head>\n<body>\n</body>\n</html>\n" },
];

export function newFileMenu(): ContextAction {
  const enabled = preferences.integratedFileEdits && !browserState.loading && Boolean(browserState.remoteId);
  return {
    label: "New",
    enabled,
    children: [
      { label: "Folder", enabled, run: makeFolder },
      { separator: true },
      ...NEW_FILE_TYPES.map(type => ({ label: type.label, enabled, run: () => void makeFile(type.name, type.contents) })),
    ],
  };
}

export function fileMenu(entry: FileEntry): ContextAction[] {
  const edits = preferences.integratedFileEdits;
  const selected = selectedEntries();
  return [
    newFileMenu(),
    { separator: true },
    { label: entry.isDir ? "Open" : "Open / download", run: () => void openEntry(entry) },
    { label: "Open mounted folder", enabled: Boolean(remoteById(entry.remoteId)?.mounted), run: () => void openMountedFolder(entry.remoteId, entry.isDir ? entry.path : parentPath(entry.path)) },
    { separator: true },
    { label: "Copy", enabled: edits, run: copyFiles },
    { label: "Cut", enabled: edits, run: cutFiles },
    { label: "Rename", enabled: edits && selected.length === 1, run: renameFile },
    { label: "Delete", enabled: edits, run: deleteFiles },
    { separator: true },
    { label: "Save for offline use", run: saveOffline },
    { label: "Remove offline copies", enabled: selected.some(isOffline), run: removeOfflineCopy },
    { label: "Clear resolved cache", enabled: selected.some(isOnlyCached), run: clearCachedCopy },
  ];
}
