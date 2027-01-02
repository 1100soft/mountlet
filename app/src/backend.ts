// Every command of the native side, and every event between it and the two windows.
//
// `test-ipc-contract.mjs` compares the names and arguments here with the Rust side. Without
// the native side (`npm run dev` in a browser), commands do nothing or give sample data.

import type { AppSettings, FileEntry, FolderSnapshot, Notice, Preferences, Remote } from "./model.ts";
import type { Failure } from "./remote_auth.ts";
import { sampleEntries, sampleRemotes, sampleSettings } from "./sample_data.ts";
import { invoke } from "@tauri-apps/api/core";
import * as events from "@tauri-apps/api/event";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";

const inTauri = "__TAURI_INTERNALS__" in window;

async function listen<T>(event: string, handler: (payload: T) => void): Promise<void> {
  if (inTauri) await events.listen<T>(event, ({ payload }) => handler(payload));
}

/** To both windows. */
async function emit(event: string, payload: unknown): Promise<void> {
  if (inTauri) await events.emit(event, payload);
}

async function emitTo(window: "main" | "browser", event: string, payload: unknown): Promise<void> {
  if (inTauri) await events.emitTo(window, event, payload);
}

export async function startupSmokeEnabled(): Promise<boolean> {
  return inTauri ? invoke<boolean>("startup_smoke_enabled") : false;
}

export async function completeStartupSmoke(checks: readonly string[], failure: string | null): Promise<boolean> {
  if (!inTauri) return false;
  return invoke<boolean>("complete_startup_smoke", { checks, failure });
}

export async function listRemotes(): Promise<Remote[]> {
  return inTauri ? invoke<Remote[]>("list_remotes") : sampleRemotes();
}

export async function ensureGooglePair(remoteId: string, companionId?: string): Promise<string[]> {
  return invoke<string[]>("ensure_google_pair", { remoteId, companionId: companionId ?? null });
}

export async function reconcileGoogleRemotes(): Promise<void> {
  if (inTauri) await invoke("reconcile_google_remotes");
}

export async function refreshRemoteUsage(remoteId: string): Promise<Remote> {
  return inTauri ? invoke<Remote>("refresh_remote_usage", { remoteId }) : (await listRemotes()).find(remote => remote.id === remoteId)!;
}

export async function startInitialMetadataIndex(): Promise<void> {
  if (inTauri) await invoke("start_initial_metadata_index");
}

export async function reorderRemotes(order: readonly string[]): Promise<void> {
  if (inTauri) await invoke("reorder_remotes", { order });
}

export async function refreshNativeTrayMenu(): Promise<void> {
  if (inTauri) await invoke("refresh_tray_menu");
}

export interface RemoteConfigData {
  googleSharedClient?: string | null;
  id: string;
  alias: string;
  provider: string;
  providerLabel: string;
  mountPath: string;
  remotePath: string;
  mountFlags: string;
  autoMount: boolean | null;
  fields: Record<string, string>;
  secretFields: string[];
  oauthClient: string | null;
}

export interface SaveRemoteConfigRequest {
  googleSharedClient?: string;
  oauthClient?: string;
  remoteId: string;
  alias: string;
  mountPath: string;
  remotePath: string;
  mountFlags: string;
  autoMount: boolean | null;
  fields: Record<string, string>;
}

export async function oauthClientAvailability(): Promise<Record<string, boolean>> {
  return inTauri ? invoke<Record<string, boolean>>("oauth_client_availability") : {};
}

export async function loadRemoteConfig(remoteId: string): Promise<RemoteConfigData> {
  return invoke<RemoteConfigData>("load_remote_config", { remoteId });
}

export async function saveRemoteConfig(request: SaveRemoteConfigRequest): Promise<string> {
  return invoke<string>("save_remote_config", { request });
}

export async function createRemote(request: {
  alias: string;
  provider: string;
  providerLabel: string;
  fields: Record<string, string>;
  googleAccount: string;
  remotePath?: string;
}): Promise<string> {
  return invoke<string>("create_remote", { request });
}

/** With `deleteCopies`, also its files on this computer. */
export async function deleteRemote(remoteId: string, deleteCopies: boolean): Promise<void> {
  await invoke("delete_remote", { remoteId, deleteCopies });
}

export async function remoteRegistrationOrder(): Promise<string[]> {
  return inTauri ? invoke<string[]>("remote_registration_order") : (await listRemotes()).map(remote => remote.id);
}

export async function autoMountRemoteIds(): Promise<string[]> {
  return inTauri ? invoke<string[]>("auto_mount_remote_ids") : [];
}

export async function loadPreferences(): Promise<Preferences | null> {
  return inTauri ? invoke<Preferences>("load_preferences") : null;
}

export async function loadAppSettings(): Promise<AppSettings> {
  return inTauri ? invoke<AppSettings>("load_app_settings") : sampleSettings();
}

export async function saveAppSettings(settings: AppSettings): Promise<AppSettings> {
  return inTauri ? invoke<AppSettings>("save_app_settings", { settings }) : settings;
}

export async function loadShortcuts(): Promise<Record<string, string[]>> {
  return inTauri ? invoke<Record<string, string[]>>("load_shortcuts") : {};
}

export async function openConfigFile(kind: "rclone" | "app" | "mounts"): Promise<void> {
  if (inTauri) await invoke("open_config_file", { kind });
}

export async function openConfigBackupFolder(): Promise<void> {
  if (inTauri) await invoke("open_config_backup_folder");
}

export async function exportConfigBundle(destination: string, password: string): Promise<string> {
  return invoke<string>("export_config_bundle", { destination, password });
}

export async function importConfigBundle(source: string, password: string): Promise<string> {
  return invoke<string>("import_config_bundle", { source, password });
}

export async function pushConfigSync(password: string): Promise<void> {
  await invoke("push_config_sync", { password });
}

export async function pullConfigSync(password: string): Promise<string> {
  return invoke<string>("pull_config_sync", { password });
}

interface ConfigSyncStatus { localChanged: boolean; remoteChanged: boolean; }
export async function configSyncStatus(): Promise<ConfigSyncStatus> {
  return inTauri ? invoke<ConfigSyncStatus>("config_sync_status") : { localChanged: false, remoteChanged: false };
}

export async function openExternal(url: string): Promise<void> {
  if (inTauri) await invoke("open_external", { url });
}

export async function quitApp(): Promise<void> {
  if (inTauri) await invoke("quit_app");
}

export interface BrowserMemory {
  paths?: Record<string, string>;
  selections?: Record<string, Record<string, { index?: number; path?: string }>>;
}

export interface SearchEntry {
  remoteId: string;
  remoteDisplay: string;
  provider: string;
  name: string;
  path: string;
  parentPath: string;
  isDir: boolean;
  size: number;
  modified: string;
  quality: "exact" | "phrase" | "filename";
}

export async function loadBrowserMemory(): Promise<BrowserMemory> {
  return inTauri ? invoke<BrowserMemory>("load_browser_memory") : {};
}

export async function persistBrowserMemory(memory: BrowserMemory): Promise<void> {
  if (inTauri) await invoke("persist_browser_memory", { memory });
}

export async function searchIndex(query: string, remoteId: string | null, limit: number): Promise<SearchEntry[]> {
  if (!inTauri) return [];
  return invoke<SearchEntry[]>("search_index", { request: { query, remoteId, limit } });
}

export async function listFolder(remoteId: string, path: string, cachedOnly = false): Promise<FolderSnapshot> {
  if (inTauri) return invoke<FolderSnapshot>("list_folder", { request: { remoteId, path }, cachedOnly });
  return { remoteId, path, revision: 1, selectedIndex: 0, entries: sampleEntries(remoteId, path) };
}

export async function invalidateFolder(remoteId: string, path: string): Promise<void> {
  if (inTauri) await invoke("invalidate_folder", { request: { remoteId, path } });
}

export async function renameRemoteEntry(remoteId: string, path: string, newName: string): Promise<void> {
  if (inTauri) await invoke("rename_entry", { request: { remoteId, path, newName } });
}

export async function createRemoteFolder(remoteId: string, path: string): Promise<void> {
  if (inTauri) await invoke("create_folder", { request: { remoteId, path } });
}

export async function createRemoteFile(remoteId: string, path: string, contents = ""): Promise<void> {
  if (inTauri) await invoke("create_file", { request: { remoteId, path, contents } });
}

export async function deleteRemoteEntry(remoteId: string, path: string, isDir: boolean): Promise<void> {
  if (inTauri) await invoke("delete_entry", { request: { remoteId, path }, isDir });
}

export type EntryToTransfer = Pick<FileEntry, "remoteId" | "path" | "isDir">;
/** What to do with items whose names are taken. `ask` changes nothing then. */
export type SameName = "ask" | "overwrite" | "keep_both";

/** Copies or moves into the folder `path`. Resolves to the names that are taken, for `ask`. */
export async function transferRemoteEntries(remoteId: string, path: string, entries: readonly EntryToTransfer[], moveEntries: boolean, sameName: SameName): Promise<string[]> {
  return inTauri ? invoke<string[]>("transfer_entries", { request: { remoteId, path, entries, moveEntries, sameName } }) : [];
}

/** The same for files and folders of this computer. */
export async function uploadLocalPaths(remoteId: string, path: string, localPaths: readonly string[], sameName: SameName): Promise<string[]> {
  return inTauri ? invoke<string[]>("upload_local_paths", { request: { remoteId, path, localPaths, sameName } }) : [];
}

export interface NativeFileDrop {
  paths: string[];
  clientX: number;
  clientY: number;
}

export async function listenNativeFileDrop(handler: (drop: NativeFileDrop) => void): Promise<void> {
  if (!inTauri) return;
  await getCurrentWebviewWindow().onDragDropEvent(event => {
    if (event.payload.type !== "drop") return;
    const scale = window.devicePixelRatio || 1;
    handler({
      paths: event.payload.paths,
      clientX: event.payload.position.x / scale,
      clientY: event.payload.position.y / scale,
    });
  });
}

export async function makeRemoteEntryOffline(remoteId: string, path: string, isDir: boolean): Promise<void> {
  if (inTauri) await invoke("make_offline", { request: { remoteId, path }, isDir });
}

/**
 * Copies with edits that are not in the cloud yet. Without a remote, of all remotes. Without
 * paths, everywhere in it. `withCache` adds copies that were not saved for offline use.
 */
export async function unsyncedCopies(remoteId: string | null, paths: readonly string[] | null, withCache: boolean): Promise<Array<{ remoteId: string; path: string }>> {
  return inTauri ? invoke<Array<{ remoteId: string; path: string }>>("unsynced_copies", { remoteId, paths, withCache }) : [];
}

export async function removeRemoteEntryOffline(remoteId: string, path: string): Promise<void> {
  if (inTauri) await invoke("remove_offline", { request: { remoteId, path } });
}

export async function removeOfflineCopies(remoteId: string | null = null): Promise<number> {
  return inTauri ? invoke<number>("remove_all_offline", { remoteId }) : 0;
}

export async function clearResolvedCache(remoteId: string | null = null, path: string | null = null): Promise<number> {
  return inTauri ? invoke<number>("clear_cache", { remoteId, path }) : 0;
}

export async function openRemoteEntry(remoteId: string, path: string): Promise<void> {
  if (inTauri) await invoke("open_entry", { request: { remoteId, path } });
}

export async function openMountedFolder(remoteId: string, path: string): Promise<void> {
  if (inTauri) await invoke("open_mounted_folder", { request: { remoteId, path } });
}

export async function openRemoteWeb(remoteId: string): Promise<void> {
  if (inTauri) await invoke("open_remote_web", { remoteId });
}

export async function reauthenticateRemote(remoteId: string): Promise<void> {
  if (inTauri) await invoke("reauthenticate_remote", { remoteId });
}

interface ConfigWizardStep {
  state: string;
  option: Record<string, unknown>;
  error: Failure | null;
  result: string;
}

export async function configWizardStep(remoteId: string, state = "", result = "", configIsLocal?: boolean): Promise<ConfigWizardStep> {
  return invoke<ConfigWizardStep>("config_wizard_step", { request: { remoteId, state, result, configIsLocal } });
}

export async function rcloneOutput(): Promise<string> {
  return inTauri ? invoke<string>("rclone_output") : "";
}

export async function appVersion(): Promise<string> {
  return inTauri ? invoke<string>("app_version") : "Browser preview";
}

export async function showStartupWindows(): Promise<void> {
  if (inTauri) await invoke("show_startup_windows");
}

export async function clipboardText(): Promise<string> {
  return inTauri ? invoke<string>("clipboard_text") : navigator.clipboard.readText();
}

export async function licenseDefaultDeviceLabel(): Promise<string> {
  return inTauri ? invoke<string>("license_default_device_label") : "Browser preview (Desktop)";
}

export async function unreportedCrash(): Promise<string> { return inTauri ? invoke<string>("unreported_crash") : ""; }
export async function markCrashReported(crash: string): Promise<void> { if (inTauri) await invoke("mark_crash_reported", { crash }); }
export async function submitBugReport(kind: "bug" | "crash", message: string, contact: string, includeLogs: boolean, crash = ""): Promise<string> {
  return invoke<string>("submit_bug_report", { kind, message, contact, includeLogs, crash });
}

export async function bugReportPreview(kind: "bug" | "crash", message: string, contact: string, includeLogs: boolean, crash = ""): Promise<string> {
  return invoke<string>("bug_report_preview", { kind, message, contact, includeLogs, crash });
}

export interface LicenseStatus {
  state: "licensed" | "trial" | "expired";
  summary: string; trialDaysRemaining: number; licenseKey: string; licensedEmail: string;
  plan: string; licenseKind: string; maxDevices: number; deviceLabel: string; expiresAt: string;
}

export async function licenseStatus(): Promise<LicenseStatus> { return invoke<LicenseStatus>("license_status"); }
export async function refreshLicense(): Promise<LicenseStatus> { return invoke<LicenseStatus>("refresh_license"); }
export async function activateLicense(key: string, deviceLabel: string): Promise<LicenseStatus> { return invoke<LicenseStatus>("activate_license", { key, deviceLabel }); }
export async function licenseDevices(): Promise<Record<string, unknown>> { return invoke<Record<string, unknown>>("license_devices"); }
export async function deactivateLicenseDevice(deviceId = ""): Promise<void> { await invoke("deactivate_license_device", { deviceId }); }

export async function notificationHistory(): Promise<Notice[]> {
  return inTauri ? invoke<Notice[]>("notification_history") : [];
}

export async function pollNotifications(): Promise<Notice[]> {
  return inTauri ? invoke<Notice[]>("poll_notifications") : [];
}

export async function markNotificationSeen(key: string): Promise<void> {
  if (inTauri) await invoke("mark_notification_seen", { key });
}

export async function markNotificationsSeen(keys: string[]): Promise<void> {
  if (inTauri && keys.length) await invoke("mark_notifications_seen", { keys });
}

export async function deleteNotification(key: string): Promise<boolean> {
  return inTauri ? invoke<boolean>("delete_notification", { key }) : true;
}

export interface OfflineConflict {
  remoteId: string;
  path: string;
  localModified: number;
  cloudModified: number;
}

/** Both can be there. `failure` is for the files that could not be synced. */
export interface SyncReport {
  conflicts: OfflineConflict[];
  failure: Failure | null;
}

export async function syncOffline(remoteId: string): Promise<SyncReport> {
  return inTauri ? invoke<SyncReport>("sync_offline", { remoteId }) : { conflicts: [], failure: null };
}

export async function changedOfflineRemotes(): Promise<string[]> {
  return inTauri ? invoke<string[]>("changed_offline_remotes") : [];
}

export async function detectRemoteCacheChanges(remoteId: string, entries: readonly Pick<FileEntry, "path" | "size" | "modified">[], accept = false): Promise<string[]> {
  return inTauri ? invoke<string[]>("detect_remote_cache_changes", { remoteId, entries, accept }) : [];
}

export async function resolveOfflineConflict(conflict: OfflineConflict, choice: "newer" | "older" | "keep_both"): Promise<void> {
  if (inTauri) await invoke("resolve_offline_conflict", { conflict, choice });
}

export async function materializeEntriesForDrag(entries: readonly Pick<FileEntry, "remoteId" | "path" | "isDir">[]): Promise<string[]> {
  return inTauri ? invoke<string[]>("materialize_entries_for_drag", { requests: entries }) : [];
}

export async function dragPreviewIcon(): Promise<string> {
  return inTauri ? invoke<string>("drag_preview_icon") : "";
}

export async function toggleRemoteMount(remoteId: string): Promise<boolean> {
  if (!inTauri) return true;
  return invoke<boolean>("toggle_mount", { remoteId });
}

interface WindowLayoutRequest {
  mode: Preferences["mode"];
  selectedIndex: number;
  remoteCount: number;
  browserItems: number;
  remoteCardTop: number;
  globalSearchHeight: number;
  browserSearchHeight: number;
  remoteChromeHeight: number;
  remoteRowHeight: number;
  remoteListMinHeight: number;
  remotePaneWidth: number;
  singleWindowWidth: number;
  browserChromeHeight: number;
  browserRowHeight: number;
  browserWidth: number;
  browserMinHeight: number;
  dialogMinHeight: number;
  availableX: number;
  availableY: number;
  availableWidth: number;
  availableHeight: number;
}

export async function applyWindowLayout(request: WindowLayoutRequest): Promise<void> {
  if (inTauri) await invoke("apply_window_layout", { request });
}

export function rememberSelection(remoteId: string, path: string, index: number, itemPath = ""): void {
  if (inTauri) void invoke("remember_selection", { request: { remoteId, path }, index, itemPath });
}

export async function setDetachedBrowser(enabled: boolean): Promise<void> {
  if (!inTauri) return;
  await invoke("set_browser_window", { enabled });
}

export async function emitBrowserState(remoteId: string, path: string, focus = false): Promise<void> {
  if (!inTauri) return;
  await invoke("set_browser_window", { enabled: true });
  await invoke("set_browser_state", { remoteId, path });
  await emitTo("browser", "browser-state", { remoteId, path, focus });
}

export async function rememberBrowserState(remoteId: string, path: string): Promise<void> {
  if (inTauri) await invoke("set_browser_state", { remoteId, path });
}

/** What the file browser shows. With `focus`, its window also gets the focus. */
export interface SharedBrowserState { remoteId: string; path: string; focus?: boolean }

export async function getBrowserState(): Promise<SharedBrowserState | null> {
  if (!inTauri) return null;
  const [remoteId, path] = await invoke<[string, string]>("get_browser_state");
  return remoteId ? { remoteId, path } : null;
}

export async function focusNativeWindow(label: "main" | "browser"): Promise<void> {
  if (inTauri) await invoke("focus_window", { label });
}

export async function setWindowPinned(pinned: boolean): Promise<void> {
  if (inTauri) await invoke("set_window_pinned", { pinned });
}

export async function listenBrowserState(handler: (value: SharedBrowserState) => void): Promise<void> {
  await listen<SharedBrowserState>("browser-state", handler);
}

export async function requestGoogleService(remoteId: string): Promise<void> {
  await emitTo("main", "google-service", remoteId);
}

export async function listenBrowserAuthStarted(handler: () => void): Promise<void> {
  await listen("browser-auth-started", handler);
}

export async function emitRemoteAuthenticated(remoteIds: string[]): Promise<void> {
  await emit("remote-authenticated", remoteIds);
}

export async function listenRemoteAuthenticated(handler: (remoteIds: string[]) => void): Promise<void> {
  await listen<string[]>("remote-authenticated", handler);
}

export interface RemoteAttention {
  remoteId: string;
  failure: Failure;
  signInAttempt?: boolean;
}

export async function emitRemoteAttention(attention: RemoteAttention): Promise<void> {
  await emit("remote-attention", attention);
}

export async function listenRemoteAttention(handler: (value: RemoteAttention) => void): Promise<void> {
  await listen<RemoteAttention>("remote-attention", handler);
}

export async function listenGoogleService(handler: (remoteId: string) => void): Promise<void> {
  await listen<string>("google-service", handler);
}

export async function emitUiPreferences(preferences: Preferences): Promise<void> {
  await emitTo("browser", "ui-preferences", preferences);
}

export async function listenUiPreferences(handler: (value: Preferences) => void): Promise<void> {
  await listen<Preferences>("ui-preferences", handler);
}

export async function listenNativeLayout(handler: (value: { browserSide: string; browserInnerHeight: number }) => void): Promise<void> {
  await listen<{ browserSide: string; browserInnerHeight: number }>("native-layout", handler);
}

export async function listenTrayAnchor(handler: () => void): Promise<void> {
  await listen("tray-anchor-changed", handler);
}

export async function listenRestoreKeyboardFocus(handler: (firstShow: boolean) => void): Promise<void> {
  await listen<boolean>("restore-keyboard-focus", handler);
}

export async function listenTrayCommand(handler: (command: string) => void): Promise<void> {
  await listen<string>("tray-command", handler);
}

export async function listenFolderUpdated(handler: (remoteId: string, path: string) => void): Promise<void> {
  await listen<{ remoteId: string; path: string }>("folder-updated", ({ remoteId, path }) => handler(remoteId, path));
}

export async function listenRemoteUsageDirty(handler: (remoteId: string) => void): Promise<void> {
  await listen<string>("remote-usage-dirty", handler);
}

interface Prerequisite {
  key: string;
  label: string;
  ready: boolean;
  detail: string;
  helpUrl: string;
}

export interface DesktopHints {
  wayland: boolean;
  gnome: boolean;
  pinSupported: boolean;
  systemName: string;
}

interface OauthPortStatus {
  available: boolean;
  owner: string;
  rclonePid: number | null;
}

export interface DriveOauthSource {
  remoteId: string;
  label: string;
  driveCustom?: boolean;
  photosCustom?: boolean;
}

export interface FileManagerOption {
  identifier: string;
  label: string;
  isSystemDefault: boolean;
  supportsNewWindow: boolean;
}

export async function checkPrerequisites(): Promise<Prerequisite[]> {
  return inTauri ? invoke<Prerequisite[]>("check_prerequisites") : [{ key: "rclone", label: "rclone", ready: true, detail: "", helpUrl: "" }];
}

export async function desktopHints(): Promise<DesktopHints> {
  if (!inTauri) {
    return { wayland: false, gnome: false, pinSupported: true, systemName: "Linux" };
  }
  return invoke<DesktopHints>("desktop_hints");
}

export async function oauthPortStatus(): Promise<OauthPortStatus> {
  if (!inTauri) return { available: true, owner: "", rclonePid: null };
  return invoke<OauthPortStatus>("oauth_port_status");
}

export async function terminateOauthRclone(): Promise<boolean> {
  return inTauri ? invoke<boolean>("terminate_oauth_rclone") : false;
}

/** Its command then fails with the kind `signInCanceled`. */
export async function cancelBrowserSignIn(): Promise<void> {
  if (inTauri) await invoke("cancel_browser_sign_in");
}

export async function driveOauthSources(): Promise<DriveOauthSource[]> {
  return inTauri ? invoke<DriveOauthSource[]>("drive_oauth_sources") : [];
}

export async function listFileManagers(): Promise<FileManagerOption[]> {
  return inTauri ? invoke<FileManagerOption[]>("list_file_managers") : [];
}

export async function openRcloneConfigTerminal(): Promise<string> {
  return invoke<string>("open_rclone_config_terminal");
}

export async function pickConfigBundlePath(save: boolean, suggested: string): Promise<string | null> {
  if (!inTauri) return null;
  return invoke<string | null>("pick_config_bundle_path", { save, suggested });
}

export async function showDesktopNotification(title: string, message: string): Promise<void> {
  if (inTauri) await invoke("show_desktop_notification", { title, message });
}

export async function fileIconDataUrl(name: string, isDir: boolean): Promise<string | null> {
  if (!inTauri) return null;
  return invoke<string | null>("file_icon_data_url", { name, isDir });
}
