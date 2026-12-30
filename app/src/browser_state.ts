// What the file browser shows: a folder of a remote, its files, and whether they are
// still loading.
//
// Work that takes time must check afterwards that its result is still wanted. Take a
// number from one of the two counters before, and compare it with the counter after.

import type { FolderSnapshot, Remote } from "./model.ts";
import { remoteById, remoteState } from "./remote_state.ts";

export const fileColumns = [["name", "Name"], ["size", "Size"], ["modified", "Modified"]] as const;
export type FileSortColumn = typeof fileColumns[number][0];

export const browserState = {
  /** ID of the remote that is shown. During a preview it is not the active one. */
  remoteId: "",
  path: "",
  /** `null` while a folder loads that was not shown before. */
  snapshot: null as FolderSnapshot | null,
  loading: false,
  error: "",
  sortColumn: "name" as FileSortColumn,
  sortAscending: true,
  /** Counts loads of a folder. */
  requestGeneration: 0,
  /** Counts choices of a remote, including previews. */
  selectionGeneration: 0,
  /** The last listing of each folder, so that choosing a remote shows it at once. */
  folders: new Map<string, FolderSnapshot>(),
};

const folderKey = (remoteId: string, path: string) => `${remoteId}:${path}`;

/** Shows a folder with what is known about it. The caller loads it afterwards. */
export function showFolder(remoteId: string, path: string): void {
  browserState.remoteId = remoteId;
  browserState.path = path;
  browserState.snapshot = browserState.folders.get(folderKey(remoteId, path)) ?? null;
  browserState.loading = !browserState.snapshot;
  browserState.error = "";
}

/** For a remote that was deleted. Results that are on their way are ignored. */
export function showNoRemote(): void {
  remoteState.active = remoteState.target = browserState.remoteId = "";
  browserState.selectionGeneration += 1;
  browserState.requestGeneration += 1;
  browserState.path = "";
  browserState.snapshot = null;
}

export function rememberFolder(listing: FolderSnapshot): void {
  browserState.folders.set(folderKey(listing.remoteId, listing.path), listing);
}

export function forgetShownFolder(): void {
  browserState.folders.delete(folderKey(browserState.remoteId, browserState.path));
}

export function isShown(remoteId: string, path: string): boolean {
  return browserState.remoteId === remoteId && browserState.path === path;
}

export function shownRemote(): Remote | undefined {
  return remoteById(browserState.remoteId);
}
