// The folder of each remote and the file in each folder that were chosen last.
//
// The native side keeps them for both windows. The page's own storage has a copy, which
// is used when the native side has no entry.

import { loadBrowserMemory, persistBrowserMemory, type BrowserMemory } from "./backend.ts";

let memory: BrowserMemory = {};

export function setBrowserMemory(loaded: BrowserMemory): void {
  memory = loaded;
}

/** Takes over what the other window has stored. */
export async function syncBrowserMemory(): Promise<void> {
  try { memory = await loadBrowserMemory(); } catch { /* Keep the in-window copy if the store is unavailable. */ }
}

export function persistBrowserFolder(remoteId: string, folderPath: string, itemPath = "", index = 0): Promise<void> {
  memory = {
    ...memory,
    selections: {
      ...memory.selections,
      [remoteId]: { ...memory.selections?.[remoteId], [folderPath]: { path: itemPath, index } },
    },
  };
  return persistBrowserPath(remoteId, folderPath);
}

export function persistBrowserPath(remoteId: string, folderPath: string): Promise<void> {
  memory = { ...memory, paths: { ...memory.paths, [remoteId]: folderPath } };
  return persistBrowserMemory(memory).catch(() => undefined);
}

export function rememberedFolderPath(remoteId: string): string {
  return memory.paths?.[remoteId] ?? localStorage.getItem(`mountlet-path:${remoteId}`) ?? "";
}

export function rememberedFolderSelection(remoteId: string, folderPath: string): { path: string; index: number } {
  const stored = memory.selections?.[remoteId]?.[folderPath];
  const path = stored?.path || localStorage.getItem(`mountlet-selection:${remoteId}:${folderPath}`) || "";
  const index = stored?.index ?? Number.parseInt(localStorage.getItem(`mountlet-selection-index:${remoteId}:${folderPath}`) ?? "", 10);
  return { path, index: Number.isFinite(index) ? index : 0 };
}
