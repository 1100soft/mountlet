// The icons of providers, buttons and files.
//
// Icons of the app are drawn in one neutral color, which is replaced by the text color of the
// theme. An image cannot take over the color of the page, so the SVG text is changed.

import { fileIconDataUrl } from "./backend.ts";
import { element } from "./dom.ts";
import type { FileEntry, Provider } from "./model.ts";

const providerAssets: Partial<Record<Provider, string>> = {
  drive: "google-drive.png", gphotos: "google-photos.svg", dropbox: "dropbox.svg",
  onedrive: "onedrive.svg", box: "box.svg", pcloud: "pcloud.png", koofr: "koofr.png",
  protondrive: "proton-drive.svg", iclouddrive: "icloud.svg", mega: "mega.svg",
  s3: "amazon-s3.svg",
};

/** By the name of the button. */
const actionAssets: Record<string, string> = {
  "App configuration": "ui-config.svg", "Push configuration": "ui-config-push.svg", "Pull configuration": "ui-config-pull.svg",
  "Sync all cached files": "ui-sync.svg", "Sync cached files for this remote": "ui-sync.svg", Sync: "ui-sync.svg",
  "Save offline": "ui-save-offline.svg",
  "Remove all offline copies": "ui-remove-offline.svg", "Remove offline files for this remote": "ui-remove-offline.svg",
  "Remove offline copies": "ui-remove-offline.svg",
  "Clear all cached files": "ui-clear-cache.svg", "Clear resolved cache for this remote": "ui-clear-cache.svg",
  "Clear resolved cache": "ui-clear-cache.svg",
  "Sort remotes": "ui-reorder.svg", Notifications: "ui-bell.svg", "Keep window visible": "ui-pin.svg",
  "Add remote": "ui-add.svg", "Show rclone output": "ui-rclone-output.svg", "Close file browser": "ui-window-close.svg",
  "Parent folder": "ui-parent.svg", "Remote root": "ui-home.svg", "Open mounted folder": "ui-folder-open.svg",
  "Refresh folder": "ui-refresh.svg",
  Copy: "ui-copy.svg", Cut: "ui-cut.svg", Paste: "ui-paste.svg", Delete: "ui-delete.svg",
  Save: "ui-save.svg", Cancel: "ui-window-close.svg",
};

const FILE_ASSETS: ReadonlyArray<readonly [asset: string, extensions: readonly string[]]> = [
  ["file-image.svg", ["jpg", "jpeg", "png", "gif", "webp", "svg", "heic"]],
  ["file-audio.svg", ["mp3", "ogg", "wav", "flac", "m4a", "wma"]],
  ["file-archive.svg", ["zip", "7z", "rar", "tar", "gz", "bz2", "xz"]],
  ["file-pdf.svg", ["pdf"]],
];

function image(className: string, alt = ""): HTMLImageElement {
  const node = element("img", className);
  node.alt = alt;
  node.draggable = false;
  return node;
}

/** Two iCloud remotes, and services that share a protocol, are told apart by their label. */
function providerAsset(provider: Provider, providerLabel: string): string | undefined {
  const label = providerLabel.toLocaleLowerCase();
  if (provider === "iclouddrive") {
    if (label === "icloud photos") return "icloud-photos.svg";
    if (label === "icloud drive") return "icloud-drive.svg";
  } else if (provider === "s3") {
    if (label.includes("cloudflare")) return "cloudflare-r2.svg";
    if (label.includes("minio")) return "minio.svg";
    if (label.includes("wasabi")) return "wasabi.svg";
  } else if (provider === "webdav") {
    if (label.includes("nextcloud")) return "nextcloud.svg";
    if (label.includes("owncloud")) return "owncloud.png";
  }
  return providerAssets[provider];
}

export function providerIcon(provider: Provider, providerLabel = ""): HTMLElement {
  const asset = providerAsset(provider, providerLabel);
  if (asset) {
    const icon = image("provider-icon", providerLabel || provider);
    icon.src = `/assets/providers/${asset}`;
    return icon;
  }
  const icon = element("span", `provider-icon provider-${provider}`, provider.slice(0, 1).toUpperCase());
  icon.setAttribute("aria-label", provider);
  return icon;
}

/** An icon button. The label chooses the icon. Without one for it, the symbol is shown. */
export function actionIcon(symbol: string, label: string): HTMLButtonElement {
  const button = element("button", "icon-button");
  button.type = "button";
  const asset = actionAssets[label];
  if (asset) button.append(chromeIcon(asset, "action-icon"));
  else button.textContent = symbol;
  button.title = label;
  button.setAttribute("aria-label", label);
  return button;
}

export function chromeIcon(asset: string, className: string): HTMLElement {
  const icon = image(className);
  icon.setAttribute("aria-hidden", "true");
  paint(icon, asset);
  return icon;
}

const svgCache = new Map<string, string>();

/** Colors the icon for the theme, or completely in `color`. */
function paint(icon: HTMLImageElement, asset: string, color = ""): void {
  icon.dataset.tintedAsset = asset;
  icon.dataset.tint = color;
  const svg = svgCache.get(asset);
  if (svg) {
    const tint = color || getComputedStyle(document.documentElement).getPropertyValue("--text").trim() || "#232629";
    const tinted = svg.replace(color ? /#(?:334155|00ff00)\b/gi : /#334155\b/gi, tint);
    icon.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(tinted)}`;
    return;
  }
  icon.src = `/assets/${asset}`;
  void fetch(icon.src).then(response => response.text()).then(text => {
    svgCache.set(asset, text);
    paint(icon, asset, color);
  }).catch(() => undefined);
}

/** After a change of the theme. */
export function refreshTintedIcons(): void {
  for (const icon of document.querySelectorAll<HTMLImageElement>("[data-tinted-asset]")) paint(icon, icon.dataset.tintedAsset!, icon.dataset.tint);
}

/** The desktop's own icon by file name, or null if there is none. */
const nativeIcons = new Map<string, string | null>();

function fileTypeIcon({ name, isDir }: FileEntry): HTMLImageElement {
  const extension = name.toLocaleLowerCase().split(".").pop() ?? "";
  const asset = isDir ? "file-folder.svg" : FILE_ASSETS.find(([, extensions]) => extensions.includes(extension))?.[0] ?? "file-document.svg";
  const icon = image("file-type-icon");
  const key = `${isDir ? "dir" : "file"}:${name}`;
  const native = nativeIcons.get(key);
  icon.src = native || `/assets/${asset}`;
  if (native === undefined) {
    void fileIconDataUrl(name, isDir).catch(() => null).then(url => {
      nativeIcons.set(key, url);
      if (url) icon.src = url;
    });
  }
  return icon;
}

/** With a badge for an offline copy (green) or a temporary one (red). */
export function fileIcon(entry: FileEntry): HTMLElement {
  const { offline, cached } = entry.cache;
  const wrapper = element("span", `file-icon ${entry.isDir ? "folder" : "document"}`);
  wrapper.append(fileTypeIcon(entry));
  if (offline || cached) {
    const badge = image(`cache-badge ${offline ? "offline" : "cached"}`, offline ? "Available offline" : "Cached local copy");
    badge.title = badge.alt;
    paint(badge, offline ? "ui-save-offline.svg" : "ui-entry-download.svg", offline ? "#00ff00" : "#ff0000");
    wrapper.append(badge);
  }
  return wrapper;
}
