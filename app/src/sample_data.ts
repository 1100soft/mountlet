// Data for looking at the page in a browser, without the native side.

import type { AppSettings, FileEntry, Remote } from "./model.ts";

const providers: Array<[Remote["provider"], string, string]> = [
  ["drive", "Personal", "Drive"], ["gphotos", "Personal", "Google Photos"],
  ["drive", "Work", "Drive"], ["dropbox", "Personal", "Dropbox"],
  ["onedrive", "Work", "OneDrive"], ["mega", "Personal", "MEGA"],
  ["protondrive", "Proton", "Proton Drive"], ["pcloud", "Archive", "pCloud"],
  ["iclouddrive", "Personal", "iCloud"], ["iclouddrive", "Photos", "iCloud"],
];

export function sampleRemotes(): Remote[] {
  return providers.map(([provider, name, providerLabel], index) => ({
    id: `${provider}-${index}`,
    name,
    provider,
    providerLabel,
    mounted: index % 3 !== 1,
    usedBytes: provider === "gphotos" || provider === "iclouddrive" ? null : (index + 1) * 370_000_000,
    totalBytes: provider === "gphotos" || provider === "iclouddrive" ? null : 15_000_000_000,
  }));
}

export function sampleEntries(remoteId: string, path: string): FileEntry[] {
  const count = path === "Projects" ? 2500 : 14;
  return Array.from({ length: count }, (_, index) => {
    const isDir = path === "" && index < 5;
    const name = isDir ? ["Archive", "Books", "Medical records", "Projects", "Records"][index] : `Document ${String(index + 1).padStart(4, "0")}.${index % 4 === 0 ? "pdf" : "docx"}`;
    const entryPath = [path, name].filter(Boolean).join("/");
    return {
      id: `${remoteId}:${entryPath}`,
      remoteId,
      path: entryPath,
      name,
      isDir,
      size: isDir ? 0 : 4096 + index * 1731,
      modified: `2026-08-${String(16 - (index % 8)).padStart(2, "0")} ${String(8 + index % 12).padStart(2, "0")}:30`,
      cache: { cached: index === 6, offline: index === 8, partial: false },
    };
  });
}

export function sampleSettings(): AppSettings {
  return {
    mountBase: "", autoMount: false, autoMountDelay: 2, startAtLogin: false,
    integratedFileEdits: false, fileManager: "", openFolderBehavior: "current_desktop",
    focusFileManager: true, windowMode: "multiple", theme: "system", zoomSteps: 0,
    fileListMaxItems: 0, remoteCheckInterval: 30, noticeInfoDisplay: "tray",
    noticeImportantDisplay: "dialog", noticeCheckInterval: 14400,
    configSyncRemote: "", configSyncPath: "Mountlet/config.mountlet", shortcuts: {},
  };
}
