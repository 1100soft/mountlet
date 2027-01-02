// Drives the built frontend in Chrome against a fake native side.
//
// Covers the behavior of the page that has no unit tests: startup, selection,
// late replies, search, focus and keyboard, for the single window, the main window
// with a detached browser, and that browser window. Input goes through the
// browser's real event pipeline. The fake can hold back a reply, which is how
// a late or reordered answer is produced on purpose.
//
//   npm run build && node scripts/test-preview.mjs [name filter]
//
// Uses an installed Chrome or Chromium (CHROME overrides the path), a private
// profile and a local server on a free port. The shipped app uses WebKit, so
// native focus and rendering still need the smoke and a person.

import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { extname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const dist = fileURLToPath(new URL("../dist", import.meta.url));
const chromePath = [process.env.CHROME, "/usr/bin/google-chrome", "/usr/bin/chromium", "/usr/bin/chromium-browser"]
  .find(path => path && existsSync(path));

/** Runs in the page before the app. Everything here must be self-contained. */
function fakeNative(options) {
  const { mode, label, state, edits } = options;
  const calls = [];
  const callbacks = new Map();
  const listeners = [];
  // Held by default, so that the remote list is redrawn only in the scenario about usage.
  const held = new Map(["alpha", "beta", "gamma"].map(id => [`refresh_remote_usage:${id}`, { calls: Infinity, waiting: [] }]));
  const failures = new Map();
  let nextId = 1;
  const remotes = [["alpha", "drive", "Drive"], ["beta", "dropbox", "Dropbox"], ["gamma", "onedrive", "OneDrive"]]
    .map(([id, provider, providerLabel]) => ({
      id, name: id[0].toUpperCase() + id.slice(1), provider, providerLabel,
      googleGroup: null, configured: true, mounted: false, usedBytes: 1000, totalBytes: 5000,
    }));
  const entry = (remoteId, path, isDir, size, modified) => ({
    id: `${remoteId}:${path}`, remoteId, path, name: path.split("/").pop(), isDir, size, modified,
    cache: { cached: false, offline: false, partial: false },
  });
  const folder = (remoteId, path) => {
    if (path === "Large") return Array.from({ length: 2500 }, (_, index) => entry(remoteId, `Large/item-${String(index).padStart(4, "0")}.txt`, false, index, "2026-01-01 10:00"));
    if (path) return ["inner-1.txt", "inner-2.txt"].map(name => entry(remoteId, `${path}/${name}`, false, 10, "2026-01-01 10:00"));
    return [
      entry(remoteId, "Folder", true, 0, "2026-01-05 10:00"), entry(remoteId, "Large", true, 0, "2026-01-04 10:00"),
      entry(remoteId, `${remoteId}-a.txt`, false, 300, "2026-01-01 10:00"),
      entry(remoteId, `${remoteId}-b.txt`, false, 100, "2026-01-03 10:00"),
      entry(remoteId, `${remoteId}-c.txt`, false, 200, "2026-01-02 10:00"),
    ];
  };
  let memory = {};
  let browser = state;
  const settings = {
    mountBase: "", autoMount: false, autoMountDelay: 600, startAtLogin: false, integratedFileEdits: false,
    fileManager: "", openFolderBehavior: "current_desktop", focusFileManager: true, windowMode: mode, theme: "light",
    zoomSteps: 0, fileListMaxItems: 0, remoteCheckInterval: 0, noticeInfoDisplay: "off", noticeImportantDisplay: "off",
    noticeCheckInterval: 0, configSyncRemote: "", configSyncPath: "Mountlet/config.mountlet", shortcuts: {},
  };
  const replies = {
    startup_smoke_enabled: () => false,
    list_remotes: () => remotes,
    load_preferences: () => ({ mode, theme: "light", zoomStep: 0, integratedFileEdits: edits, fileListMaxItems: 0 }),
    load_app_settings: () => settings, list_file_managers: () => [],
    load_shortcuts: () => ({}),
    load_browser_memory: () => memory,
    persist_browser_memory: ({ memory: next }) => { memory = next; },
    remote_registration_order: () => remotes.map(remote => remote.id),
    auto_mount_remote_ids: () => [],
    license_status: () => ({ state: "licensed", summary: "", trialDaysRemaining: 0, licenseKey: "", licensedEmail: "", plan: "", licenseKind: "", maxDevices: 1, deviceLabel: "", expiresAt: "" }),
    desktop_hints: () => ({ wayland: false, gnome: false, pinSupported: true, systemName: "Linux" }),
    check_prerequisites: () => [{ key: "rclone", label: "rclone", ready: true, detail: "", helpUrl: "" }],
    refresh_remote_usage: ({ remoteId }) => ({ ...remotes.find(remote => remote.id === remoteId), usedBytes: 3072 }),
    config_sync_status: () => ({ localChanged: false, remoteChanged: false }),
    notification_history: () => [], poll_notifications: () => [], changed_offline_remotes: () => [],
    detect_remote_cache_changes: () => [], unreported_crash: () => "",
    get_browser_state: () => browser,
    set_browser_state: ({ remoteId, path }) => { browser = [remoteId, path]; },
    list_folder: ({ request }) => ({ remoteId: request.remoteId, path: request.path, revision: 1, selectedIndex: 0, entries: folder(request.remoteId, request.path) }),
    search_index: ({ request }) => ["one", "two", "three"].map(number => ({
      remoteId: request.remoteId ?? "beta", remoteDisplay: "Beta", provider: "dropbox", name: `${request.query}-${number}.txt`,
      path: `Folder/${request.query}-${number}.txt`, parentPath: "Folder", isDir: false, size: 1, modified: "2026-01-01 10:00", quality: "exact",
    })),
  };
  const deliver = (event, payload) => {
    for (const listener of listeners) if (listener.event === event) callbacks.get(listener.handler)?.({ event, id: listener.id, payload });
  };
  const subject = args => args?.request?.query ?? args?.request?.remoteId ?? args?.remoteId ?? "";
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label }, currentWebview: { label, windowLabel: label } },
    transformCallback(callback) { const id = nextId++; callbacks.set(id, callback); return id; },
    unregisterCallback(id) { callbacks.delete(id); },
    async invoke(command, args) {
      if (command === "plugin:event|listen") { const id = nextId++; listeners.push({ id, event: args.event, handler: args.handler }); return id; }
      calls.push({ command, args: structuredClone(args ?? null), subject: subject(args) });
      const key = `${command}:${subject(args)}`;
      if (failures.has(key)) throw structuredClone(failures.get(key));
      const reply = structuredClone(replies[command]?.(args) ?? null);
      const hold = held.get(key);
      if (hold?.calls) { hold.calls -= 1; await new Promise(release => hold.waiting.push(release)); }
      if (failures.has(key)) throw structuredClone(failures.get(key)); // Set while the call was held.
      return reply;
    },
  };
  localStorage.setItem("mountlet-add-remote-tutorial-seen", "1");
  window.fake = {
    calls, deliver, replies,
    fail(key, error) { failures.set(key, error); },
    // Holds back the next reply only, so that a newer request can overtake it.
    hold(key) { held.set(key, { calls: 1, waiting: [] }); },
    waiting(key) { return held.get(key)?.waiting.length ?? 0; },
    release(key) { const waiting = held.get(key)?.waiting ?? []; held.delete(key); waiting.forEach(release => release()); },
  };
}

// Reads the state that a person can see. Runs in the page.
function visibleState() {
  const text = selector => document.querySelector(selector)?.textContent ?? null;
  const active = document.activeElement;
  return {
    active: document.querySelector(".remote-card.selected")?.dataset.remoteId ?? null,
    preview: document.querySelector(".remote-card.previewing")?.dataset.remoteId ?? null,
    title: text(".browser-title strong"),
    path: text(".path-text"),
    rows: [...document.querySelectorAll(".file-row")].map(row => row.dataset.entryPath),
    selectedRows: [...document.querySelectorAll(".file-row.selected")].map(row => row.dataset.entryPath),
    global: [...document.querySelectorAll(".search-result")].map(row => row.querySelector(".search-result-text").textContent),
    globalSelected: text(".search-result.selected .search-result-text"),
    globalStatus: text(".global-search-status"),
    remote: [...document.querySelectorAll(".remote-search-result")].map(row => row.firstElementChild.textContent),
    remoteSelected: document.querySelector(".remote-search-result.selected")?.firstElementChild.textContent ?? null,
    focus: active?.matches(".file-viewport") ? "files" : active?.matches(".remote-card") ? `card:${active.dataset.remoteId}`
      : active?.matches(".browser-pane .search-input") ? "remote-search" : active?.matches(".search-input") ? "global-search" : active?.tagName ?? null,
  };
}

// `before` runs in the page before the app starts, and `ready` is then the state to wait for.
const tests = [];
const test = (name, options, body) => tests.push({ name, options: { mode: "single", ...options }, body });
const root = id => ["Folder", "Large", `${id}-a.txt`, `${id}-b.txt`, `${id}-c.txt`];

test("startup shows the window before license, rclone and remotes", {}, async page => {
  const order = await page.run(() => window.fake.calls.map(call => call.command));
  for (const later of ["license_status", "check_prerequisites", "list_remotes", "list_folder"]) {
    assert(order.indexOf("show_startup_windows") < order.indexOf(later), `${later} came before the window`);
  }
  await page.until({ active: "alpha", title: "Alpha (Drive)", path: "Remote root", rows: root("alpha"), focus: "card:alpha" });
});

test("a click selects a remote; hovering only previews it", {}, async page => {
  await page.click(card("beta"));
  await page.until({ active: "beta", title: "Beta (Dropbox)", rows: root("beta"), preview: null });
  await page.hover(card("gamma"));
  await page.until({ active: "beta", preview: "gamma", title: "Gamma (OneDrive)", rows: root("gamma") });
  await page.hover(".browser-title");
  await page.until({ active: "beta", preview: null, title: "Beta (Dropbox)", rows: root("beta") });
});

test("a late folder reply never replaces the current remote", {}, async page => {
  await page.hold("list_folder:gamma");
  await page.click(card("gamma"));
  await page.waiting("list_folder:gamma");
  await page.click(card("beta"));
  await page.until({ active: "beta", rows: root("beta") });
  await page.release("list_folder:gamma");
  await page.settle();
  await page.until({ active: "beta", title: "Beta (Dropbox)", rows: root("beta") });
  // Sorting draws from the stored folder, which the late reply must not replace.
  await page.click(".file-sort-button:nth-child(1)");
  await page.settle();
  assert.deepEqual((await page.state()).rows, ["Large", "Folder", "beta-c.txt", "beta-b.txt", "beta-a.txt"]);
});

test("a usage reply updates its own card only", {}, async page => {
  await page.click(card("gamma"));
  await page.waiting("refresh_remote_usage:beta");
  await page.release("refresh_remote_usage:beta");
  await page.settle();
  const usage = await page.run(() => [...document.querySelectorAll(".usage-text")].map(node => node.textContent));
  assert.deepEqual(usage, ["1000 B/4.9 KB", "3.0 KB/4.9 KB", "1000 B/4.9 KB"]);
  await page.until({ active: "gamma", rows: root("gamma"), focus: "card:gamma" });
});

test("moving a remote shows at once", {}, async page => {
  await page.key("ArrowDown", "Shift");
  await page.settle();
  assert.deepEqual(await page.run(() => [...document.querySelectorAll(".remote-card")].map(item => item.dataset.remoteId)), ["beta", "alpha", "gamma"]);
  await page.until({ active: "alpha", focus: "card:alpha" });
});

test("a drive is mounted again if its new settings cannot be saved", {}, async page => {
  await page.run(() => {
    const beta = window.fake.replies.list_remotes().find(remote => remote.id === "beta");
    beta.mounted = true;
    Object.assign(window.fake.replies, {
      toggle_mount: () => beta.mounted = !beta.mounted,
      load_remote_config: () => ({
        id: "beta", alias: "Beta", provider: "dropbox", providerLabel: "Dropbox", mountPath: "/fixture/Beta", remotePath: "", mountFlags: "",
        autoMount: null, fields: {}, secretFields: [], oauthClient: "rclone",
      }),
      drive_oauth_sources: () => [], oauth_client_availability: () => ({}), oauth_port_status: () => ({ available: true }),
    });
    window.fake.fail("save_remote_config:beta", { kind: null, message: "Fixture: the folder is taken" });
    window.fake.deliver("tray-command", "refresh");
  });
  await page.settle();
  await page.run(() => window.fake.deliver("tray-command", "remote-action:config:beta"));
  await page.shown(".modal-dialog form", "Remote name");
  await page.run(() => {
    const field = [...document.querySelectorAll(".modal-dialog label")].find(label => label.textContent.startsWith("Remote name")).querySelector("input");
    field.value = "Renamed";
    field.dispatchEvent(new Event("input", { bubbles: true }));
  });
  await page.run(() => document.querySelector(".modal-dialog .dialog-actions .primary").click());
  await page.shown(".owned-dialog", "Unmount, save, and mount");
  await page.press(".owned-dialog", "Continue");
  await page.settle();
  assert.equal(await page.count("save_remote_config"), 1);
  assert.equal(await page.run(() => window.fake.replies.list_remotes().find(remote => remote.id === "beta").mounted), true);
});

test("a visited remote appears from the cache without waiting", {}, async page => {
  await page.click(card("beta"));
  await page.until({ active: "beta", rows: root("beta") });
  await page.hold("list_folder:alpha");
  await page.click(card("alpha"));
  await page.waiting("list_folder:alpha");
  await page.until({ active: "alpha", title: "Alpha (Drive)", rows: root("alpha") });
  await page.release("list_folder:alpha");
});

test("the keyboard moves through remotes, folders and back", {}, async page => {
  await page.key("ArrowDown");
  await page.until({ active: "beta", focus: "card:beta" });
  await page.key("ArrowUp");
  await page.key("ArrowUp");
  await page.until({ active: "alpha", focus: "card:alpha", rows: root("alpha") });
  await page.key("ArrowRight");
  await page.until({ focus: "files", selectedRows: ["Folder"] });
  await page.key("ArrowDown", "Shift");
  await page.until({ selectedRows: ["Folder", "Large"] });
  await page.key("Home");
  await page.key("Enter");
  await page.until({ path: "Folder", rows: ["Folder/inner-1.txt", "Folder/inner-2.txt"], focus: "files" });
  await page.key("End");
  await page.until({ selectedRows: ["Folder/inner-2.txt"] });
  await page.key("Backspace");
  await page.until({ path: "Remote root", selectedRows: ["Folder"], focus: "files" });
  await page.key("ArrowLeft");
  await page.until({ focus: "card:alpha" });
});

test("a remote keeps its folder and selection", {}, async page => {
  await page.key("ArrowRight");
  await page.key("Enter");
  await page.until({ path: "Folder", focus: "files" });
  await page.key("End");
  await page.until({ selectedRows: ["Folder/inner-2.txt"] });
  await page.click(card("beta"));
  await page.until({ active: "beta", path: "Remote root" });
  await page.click(card("alpha"));
  await page.until({ active: "alpha", path: "Folder", selectedRows: ["Folder/inner-2.txt"] });
  // The other window and the next launch read what was saved.
  await page.settle();
  const { memory } = await page.run(() => window.fake.calls.filter(call => call.command === "persist_browser_memory").at(-1).args);
  assert.equal(memory.paths.alpha, "Folder");
  assert.deepEqual(memory.selections.alpha.Folder, { path: "Folder/inner-2.txt", index: 1 });
});

test("a large folder renders only the visible rows", {}, async page => {
  await page.key("ArrowRight");
  await page.key("ArrowDown");
  await page.key("Enter");
  await page.until({ path: "Large", focus: "files", selectedRows: ["Large/item-0000.txt"] });
  const top = (await page.state()).rows;
  await page.key("End");
  await page.until({ selectedRows: ["Large/item-2499.txt"] });
  const bottom = (await page.state()).rows;
  for (const rows of [top, bottom]) assert(rows.length > 5 && rows.length < 80, `${rows.length} rows are in the page`);
});

test("file columns sort and keep folders first", {}, async page => {
  const sizes = ".file-sort-button:nth-child(2)";
  await page.click(sizes);
  await page.until({ rows: ["Folder", "Large", "alpha-b.txt", "alpha-c.txt", "alpha-a.txt"] });
  await page.click(sizes);
  await page.until({ rows: ["Folder", "Large", "alpha-a.txt", "alpha-c.txt", "alpha-b.txt"] });
});

test("search in all remotes ignores a late reply and opens a result", {}, async page => {
  await page.key("f");
  await page.until({ focus: "global-search" });
  await page.hold("search_index:o");
  await page.type("o");
  await page.waiting("search_index:o");
  await page.type("k");
  await page.until({ global: ["ok-one.txt", "ok-two.txt", "ok-three.txt"], globalStatus: "3 results", globalSelected: "ok-one.txt" });
  await page.release("search_index:o");
  await page.settle();
  await page.until({ global: ["ok-one.txt", "ok-two.txt", "ok-three.txt"], focus: "global-search" });
  await page.key("ArrowDown");
  await page.until({ globalSelected: "ok-two.txt", title: "Beta (Dropbox)", path: "Folder", focus: "global-search" });
  await page.key("Escape");
  await page.until({ focus: "card:beta" });
  await page.click('.search-result[data-result-index="0"]');
  await page.until({ focus: "files", active: "beta", path: "Folder" });
});

test("search in one remote stays with that remote", {}, async page => {
  await page.key("ArrowRight");
  await page.key("f");
  await page.until({ focus: "remote-search" });
  await page.type("ab");
  await page.until({ remote: ["ab-one.txt", "ab-two.txt", "ab-three.txt"], remoteSelected: "ab-one.txt" });
  const searched = await page.run(() => window.fake.calls.filter(call => call.command === "search_index").at(-1).args.request);
  assert.deepEqual(searched, { query: "ab", remoteId: "alpha", limit: 50 });
  await page.key("Enter");
  await page.until({ focus: "files", path: "Folder" });
});

test("reopening from the tray restores the last owner of the focus", {}, async page => {
  await page.key("ArrowRight");
  await page.until({ focus: "files" });
  await page.run(() => { window.dispatchEvent(new Event("blur")); document.activeElement.blur(); });
  await page.run(() => window.fake.deliver("restore-keyboard-focus", false));
  await page.until({ focus: "files" });
  await page.click(card("beta")); // A real click right after reopening counts.
  await page.until({ active: "beta", focus: "card:beta" });
  await page.key("f");
  await page.run(() => window.fake.deliver("restore-keyboard-focus", true));
  await page.until({ focus: "card:beta" });
});

test("the kind of a failure decides about signing in, not its wording", {}, async page => {
  const shown = () => page.run(() => ({
    signIn: Boolean(document.querySelector(".browser-sign-in-layer")),
    status: document.querySelector(".browser-status-text")?.textContent,
    dialog: document.querySelector(".modal-dialog:not(.browser-sign-in-dialog)")?.textContent ?? "",
  }));
  const attention = (kind, message) => page.run(failure => window.fake.deliver("remote-attention", { remoteId: "alpha", failure }), { kind, message });
  await attention(null, "Fixture: unauthorized, token expired");
  await page.settle();
  assert.deepEqual(await shown(), { signIn: false, status: "Fixture: unauthorized, token expired", dialog: "" });
  await page.run(() => window.fake.fail("toggle_mount:alpha", { kind: "mountFolderNotEmpty", message: "Fixture: invalid token" }));
  await page.click(".mount-toggle");
  await page.settle();
  const failed = await shown();
  assert(!failed.signIn && failed.dialog.includes("Fixture: invalid token"), JSON.stringify(failed));
  await page.key("Escape");
  await attention("signInRequired", "Fixture: plain words");
  await page.settle();
  assert.equal((await shown()).signIn, true);
});

test("renaming never replaces another item", { edits: true }, async page => {
  const rename = async name => {
    await page.key("F2");
    await page.until({ focus: "INPUT" });
    await page.run(() => document.activeElement.select());
    await page.type(name);
    await page.key("Enter");
    await page.settle();
    return page.run(() => ({
      dialog: document.querySelector(".modal-dialog")?.textContent ?? "",
      names: window.fake.calls.filter(call => call.command === "rename_entry").map(call => call.args.request.newName),
    }));
  };
  await page.key("ArrowRight");
  await page.key("End");
  await page.until({ selectedRows: ["alpha-c.txt"] });
  const refused = await rename("ALPHA-b.txt");
  assert.deepEqual(refused.names, []);
  assert(refused.dialog.includes("ALPHA-b.txt already exists"), refused.dialog);
  await page.key("Escape");
  await page.run(() => document.querySelector(".file-viewport").focus());
  assert.deepEqual((await rename("Alpha-C.txt")).names, ["Alpha-C.txt"]); // Only the case changes.
});

test("a failed drag to another program explains itself", { edits: true }, async page => {
  await page.run(() => {
    window.fake.fail("materialize_entries_for_drag:", { kind: "notFound", message: "Fixture: it is gone" });
    document.querySelectorAll(".file-row")[2].dispatchEvent(new DragEvent("dragstart", { dataTransfer: new DataTransfer(), bubbles: true }));
    window.dispatchEvent(new DragEvent("dragleave", { clientX: 0, clientY: 0 }));
  });
  await page.settle();
  assert.equal(await page.run(() => document.querySelector(".toast")?.textContent), "Could not export dragged items: Fixture: it is gone");
});

const main = { mode: "multiple" };
test("detached mode: the main window sends each selection to the browser", main, async page => {
  await page.until({ title: null, active: "alpha" });
  await page.settle();
  const before = await page.run(() => window.fake.calls.length);
  await page.click(card("beta"));
  await page.until({ active: "beta", title: null });
  await page.settle();
  // The browser is told at once and again when the folder is known.
  const notify = ["set_browser_window", "set_browser_state", "plugin:event|emit_to"];
  const order = await page.run(start => window.fake.calls.slice(start).map(call => call.command), before);
  const steps = ["load_browser_memory", ...notify, "list_folder", "persist_browser_memory", ...notify];
  assert.deepEqual(order.filter(command => steps.includes(command)), steps); // Background timers also make calls.
  const sent = await page.run(() => window.fake.calls.filter(call => call.command === "plugin:event|emit_to").at(-1).args);
  assert.equal(sent.event, "browser-state");
  assert.equal(sent.target.label, "browser");
  assert.deepEqual(sent.payload, { remoteId: "beta", path: "", focus: false });
  await page.key("ArrowRight");
  await page.settle();
  const focused = await page.run(() => window.fake.calls.filter(call => call.command === "focus_window").at(-1).args);
  assert.deepEqual(focused, { label: "browser" });
});

const detached = { mode: "multiple", label: "browser", query: "?browser=1", state: ["beta", "Folder"] };
test("browser window: opens the state of the main window", detached, async page => {
  await page.until({ active: null, title: "Beta (Dropbox)", path: "Folder", rows: ["Folder/inner-1.txt", "Folder/inner-2.txt"], focus: "files" });
  await page.key("Backspace");
  await page.until({ path: "Remote root", rows: root("beta"), selectedRows: ["Folder"] });
  await page.key("ArrowLeft");
  await page.settle();
  const focused = await page.run(() => window.fake.calls.filter(call => call.command === "focus_window").at(-1).args);
  assert.deepEqual(focused, { label: "main" });
});

test("browser window: only the newest selection is shown", detached, async page => {
  await page.hold("list_folder:gamma");
  await page.run(() => window.fake.deliver("browser-state", { remoteId: "gamma", path: "" }));
  await page.waiting("list_folder:gamma");
  await page.run(() => window.fake.deliver("browser-state", { remoteId: "alpha", path: "", focus: true }));
  await page.until({ title: "Alpha (Drive)", rows: root("alpha"), focus: "files" });
  await page.release("list_folder:gamma");
  await page.settle();
  await page.until({ title: "Alpha (Drive)", rows: root("alpha") });
});

test("the list keeps the focus after a rename and after opening a file", { edits: true }, async page => {
  await page.click('[data-entry-path="alpha-a.txt"]');
  await page.key("F2");
  await page.type("z");
  await page.key("Enter");
  await page.called("rename_entry");
  await page.settle();
  await page.until({ focus: "files" });
  await page.key("Enter");
  await page.called("open_entry");
  await page.settle();
  await page.until({ focus: "files" });
});

test("a paste stays in the folder where it began", { edits: true }, async page => {
  await page.click('[data-entry-path="alpha-a.txt"]');
  await page.key("ArrowDown", "Shift");
  await page.press(".file-actions", "Cut");
  await page.click(card("beta"));
  await page.until({ rows: root("beta") });
  await page.hold("transfer_entries:beta");
  await page.press(".file-actions", "Paste");
  await page.waiting("transfer_entries:beta");
  await page.click(card("gamma"));
  await page.until({ rows: root("gamma") });
  await page.release("transfer_entries:beta");
  await page.settle();
  assert.deepEqual(await page.requests("transfer_entries"), [{
    remoteId: "beta", path: "", moveEntries: true, sameName: "ask",
    entries: ["alpha-a.txt", "alpha-b.txt"].map(path => ({ remoteId: "alpha", path, isDir: false })),
  }]);
});

test("a paste asks about names that are taken", { edits: true }, async page => {
  await page.run(() => { window.fake.replies.transfer_entries = ({ request }) => request.sameName === "ask" ? ["alpha-a.txt"] : []; });
  await page.click('[data-entry-path="alpha-a.txt"]');
  await page.press(".file-actions", "Cut");
  await page.click(card("beta"));
  await page.until({ rows: root("beta") });
  const answers = async () => (await page.requests("transfer_entries")).map(request => request.sameName);
  const pasteIsPossible = () => page.run(() => !document.querySelector('[data-action="Paste"]').disabled);
  await page.press(".file-actions", "Paste");
  await page.shown(".owned-dialog", "Beta already has alpha-a.txt.");
  await page.press(".owned-dialog", "Cancel");
  await page.settle();
  assert.deepEqual(await answers(), ["ask"]);
  assert(await pasteIsPossible(), "The cut file is gone although nothing was pasted");
  await page.press(".file-actions", "Paste");
  await page.shown(".owned-dialog", "Beta already has");
  await page.press(".owned-dialog", "Overwrite");
  await page.settle();
  assert.deepEqual(await answers(), ["ask", "ask", "overwrite"]);
  assert(!await pasteIsPossible());
});

const editedCopies = () => {
  let edits = [{ remoteId: "alpha", path: "alpha-a.txt" }];
  window.fake.replies.unsynced_copies = () => edits;
  window.fake.replies.sync_offline = () => { edits = []; return { conflicts: [], failure: null }; };
};

test("removing offline files asks about edits that are only here", {}, async page => {
  await page.run(editedCopies);
  const remove = async () => {
    await page.run(() => window.fake.deliver("tray-command", "remote-action:remove-offline:alpha"));
    await page.shown(".owned-dialog", "Remove files saved");
    await page.press(".owned-dialog", "Remove");
    await page.settle();
  };
  await remove();
  await page.shown(".owned-dialog", "Changes in alpha-a.txt are only on this computer.");
  await page.press(".owned-dialog", "Cancel");
  await page.settle();
  assert.equal(await page.count("remove_all_offline"), 0);
  await remove();
  await page.press(".owned-dialog", "Discard changes");
  await page.settle();
  assert.deepEqual([await page.count("sync_offline"), await page.count("remove_all_offline")], [0, 1]);
  await remove();
  await page.press(".owned-dialog", "Sync now");
  await page.settle();
  assert.deepEqual([await page.count("sync_offline"), await page.count("remove_all_offline")], [1, 2]);
  await remove();
  assert.equal(await page.count("remove_all_offline"), 3);
  // If the edits cannot be uploaded, the files stay.
  await page.run(editedCopies);
  await page.run(() => window.fake.fail("sync_offline:alpha", { kind: null, message: "Fixture: no connection" }));
  await remove();
  await page.press(".owned-dialog", "Sync now");
  await page.shown(".owned-dialog", "Fixture: no connection");
  assert.equal(await page.count("remove_all_offline"), 3);
});

test("deleting a remote asks about its offline files", {}, async page => {
  await page.run(editedCopies);
  await page.run(() => Object.assign(window.fake.replies, {
    load_remote_config: ({ remoteId }) => ({
      id: remoteId, alias: remoteId, provider: "dropbox", providerLabel: "Dropbox", mountPath: "", remotePath: "", mountFlags: "",
      autoMount: null, fields: {}, secretFields: [], oauthClient: "rclone",
    }),
    drive_oauth_sources: () => [], oauth_client_availability: () => ({}), oauth_port_status: () => ({ available: true }),
    delete_remote: ({ remoteId }) => { const all = window.fake.replies.list_remotes(); all.splice(all.findIndex(remote => remote.id === remoteId), 1); },
  }));
  const startDeleting = async id => {
    await page.run(name => window.fake.deliver("tray-command", `remote-action:config:${name}`), id);
    await page.shown(".modal-dialog form", "Remote name");
    await page.run(() => document.querySelector(".modal-dialog .dialog-actions .danger").click());
    await page.shown(".owned-dialog", "Also delete its offline files");
  };
  await startDeleting("beta");
  assert(await page.run(() => document.querySelector(".owned-dialog input").checked), "The files must be deleted by default");
  await page.press(".owned-dialog", "Delete");
  await page.shown(".owned-dialog", "are only on this computer");
  await page.press(".owned-dialog", "Cancel");
  await page.settle();
  assert.equal(await page.count("delete_remote"), 0);
  await page.run(() => document.querySelector(".modal-dialog .dialog-actions .danger").click());
  await page.shown(".owned-dialog", "Also delete its offline files");
  await page.press(".owned-dialog", "Delete");
  await page.shown(".owned-dialog", "are only on this computer");
  await page.press(".owned-dialog", "Sync now");
  await page.called("delete_remote");
  await page.settle();
  // Files that stay need no question about their edits.
  await page.run(editedCopies);
  await startDeleting("gamma");
  await page.run(() => document.querySelector(".owned-dialog input").click());
  await page.press(".owned-dialog", "Delete");
  await page.settle();
  const deleted = await page.run(() => window.fake.calls.filter(call => call.command === "delete_remote").map(call => call.args));
  assert.deepEqual(deleted, [{ remoteId: "beta", deleteCopies: true }, { remoteId: "gamma", deleteCopies: false }]);
});

test("a remote that cannot be synced does not hold up the others", {}, async page => {
  await page.run(() => {
    window.fake.replies.changed_offline_remotes = () => ["deleted", "alpha", "beta"];
    window.fake.fail("sync_offline:alpha", { kind: null, message: "Fixture: signed out" });
  });
  await page.called("sync_offline");
  await page.settle();
  const synced = await page.run(() => window.fake.calls.filter(call => call.command === "sync_offline").map(call => call.args.remoteId));
  assert.deepEqual(synced.slice(0, 2), ["alpha", "beta"]);
});

test("a file that cannot be synced does not hide a conflict", {}, async page => {
  await page.run(() => Object.assign(window.fake.replies, {
    sync_offline: () => ({
      conflicts: [{ remoteId: "alpha", path: "both.txt", localModified: 2, cloudModified: 1 }],
      failure: { kind: null, message: "Fixture: gone.txt is missing" },
    }),
    resolve_offline_conflict: () => null,
  }));
  await page.run(() => window.fake.deliver("tray-command", "remote-action:sync:alpha"));
  await page.shown(".owned-dialog, .modal-dialog", "both.txt changed both locally and in the cloud");
  await page.run(() => document.querySelector(".modal-dialog .primary, .owned-dialog .primary").click());
  await page.called("resolve_offline_conflict");
  await page.shown(".owned-dialog, .modal-dialog", "Fixture: gone.txt is missing");
});

test("a failed move keeps the cut files", { edits: true }, async page => {
  await page.run(() => window.fake.fail("transfer_entries:beta", { kind: null, message: "Fixture: no space" }));
  await page.click('[data-entry-path="alpha-a.txt"]');
  await page.press(".file-actions", "Cut");
  await page.click(card("beta"));
  await page.until({ rows: root("beta") });
  await page.press(".file-actions", "Paste");
  await page.shown(".browser-status", "Fixture: no space");
  assert(await page.run(() => !document.querySelector('[data-action="Paste"]').disabled));
});

test("a click beside a notice counts as closing it", {}, async page => {
  await page.run(() => {
    window.fake.replies.poll_notifications = () => [{ key: "n1", title: "Notice", message: "", level: "info", critical: true, url: "", updatedAt: "", seen: false, deletable: false }];
  });
  await page.shown(".notice-detail");
  await page.clickAt(3, 3);
  await page.called("mark_notification_seen");
});

test("a sign-in can start again after another dialog replaced its question", {}, async page => {
  await page.run(() => {
    window.fake.replies.list_remotes().find(remote => remote.id === "beta").provider = "iclouddrive";
    window.fake.replies.config_wizard_step = () => ({ state: "s", option: { Name: "config_2fa", Type: "string", Help: "Code" }, error: null, result: "" });
    window.fake.deliver("tray-command", "refresh");
  });
  await page.settle();
  for (const attempt of [1, 2]) {
    await page.run(() => document.querySelector('.remote-card[data-remote-id="beta"]').dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true })));
    await page.press(".context-menu", "Reauthenticate");
    await page.shown(".owned-dialog", "Code");
    assert.equal(await page.count("config_wizard_step"), attempt);
    await page.run(() => window.fake.deliver("tray-command", "settings"));
    await page.shown(".app-settings-dialog");
    await page.key("Escape");
    await page.settle();
  }
});

test("a sign-in that waits for the browser can be canceled", {}, async page => {
  const signIn = async () => {
    await page.run(() => document.querySelector('.remote-card[data-remote-id="beta"]').dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true })));
    await page.press(".context-menu", "Reauthenticate");
  };
  await page.hold("reauthenticate_remote:beta");
  await signIn();
  await page.waiting("reauthenticate_remote:beta");
  await page.run(() => window.fake.deliver("browser-auth-started", null));
  await page.press(".browser-auth-notice", "Cancel sign-in");
  await page.called("cancel_browser_sign_in");
  await page.run(() => window.fake.fail("reauthenticate_remote:beta", { kind: "signInCanceled", message: "The sign-in was canceled." }));
  await page.release("reauthenticate_remote:beta");
  await page.settle();
  assert.equal(await page.run(() => document.querySelector(".browser-auth-notice, .owned-dialog, .browser-sign-in-layer")?.className ?? ""), "");
  await signIn();
  await page.settle();
  assert.equal(await page.count("reauthenticate_remote"), 2);
});

test("the License dialog stops watching the clipboard when it closes", {}, async page => {
  await page.run(() => { const status = { ...window.fake.replies.license_status(), licenseKey: "MNT-1" }; window.fake.replies.license_status = () => status; });
  await page.menu("App", "License");
  await page.shown(".license-form");
  await page.called("clipboard_text");
  await page.key("Escape");
  await pause(500);
  const before = await page.count("clipboard_text");
  await pause(1000);
  assert.equal(await page.count("clipboard_text"), before);
});

test("a failed deactivation is shown", {}, async page => {
  await page.run(() => {
    window.fake.replies.license_devices = () => ({ devices: [{ deviceId: "d2", deviceLabel: "Other" }] });
    window.fake.fail("deactivate_license_device:", "The server did not answer.");
  });
  await page.menu("App", "License");
  for (const [button, place] of [["Deactivate", ".license-devices"], ["Deactivate this device", ".license-device-section"]]) {
    await page.shown(place);
    await page.press(place, button);
    await page.press(".owned-dialog", "Deactivate");
    await page.shown(".owned-dialog", "The server did not answer.");
    await page.press(".owned-dialog", "Close");
  }
});

test("settings that cannot be saved stay open with a message", {}, async page => {
  await page.run(() => window.fake.fail("save_app_settings:", "The disk is full."));
  await page.menu("App", "License");
  await page.key("Escape");
  for (const [bar, item, dialog] of [["Config", "Set config sync location", ".app-settings-dialog"], ["Help", "Keyboard shortcuts", ".shortcuts-dialog"]]) {
    await page.menu(bar, item);
    await page.shown(dialog);
    await page.run(name => {
      if (name === ".shortcuts-dialog") { document.querySelector(".shortcut-input").dispatchEvent(new KeyboardEvent("keydown", { key: "F9", bubbles: true })); return; }
      const field = document.querySelector(`${name} input[type=text]`);
      field.value += "x";
      field.dispatchEvent(new Event("input", { bubbles: true }));
    }, dialog);
    await page.press(dialog, "Save");
    await page.shown(".owned-dialog", "The disk is full.");
    await page.press(".owned-dialog", "Close");
    assert(await page.run(name => [...document.querySelectorAll(`${name} button`)].some(button => button.textContent === "Save" && !button.disabled), dialog));
    await page.key("Escape");
    await page.settle();
  }
});

test("two quick clicks on Save save the settings once", {}, async page => {
  await page.menu("Config", "Set config sync location");
  await page.run(() => {
    const field = document.querySelector(".app-settings-dialog input[type=text]");
    field.value += "x";
    field.dispatchEvent(new Event("input", { bubbles: true }));
    const save = document.querySelector(".app-settings-dialog [data-dialog-confirm]");
    save.click();
    save.click();
  });
  await page.settle();
  assert.equal(await page.count("save_app_settings"), 1);
});

const plainBrowser = { before: () => { delete window.__TAURI_INTERNALS__; }, ready: { active: "drive-0" } };
test("the page shows sample data in a plain browser", plainBrowser, async page => {
  await page.shown(".remote-pane", "Proton");
  await page.shown(".browser-pane", "Medical records");
});

test("a menu closes on a click beside it, even after a click on its separator", {}, async page => {
  await page.click(".menu-button");
  await page.click(".context-menu hr");
  await page.shown(".context-menu");
  await page.click(".browser-title");
  assert.equal(await page.run(() => document.querySelectorAll(".context-menu").length), 0);
});

test("the focus returns after a dialog and after a menu", {}, async page => {
  await page.key("ArrowRight");
  await page.until({ focus: "files" });
  await page.menu("App", "License");
  await page.shown(".license-form");
  await page.key("Escape");
  await page.until({ focus: "files" });
  await page.click(card("beta"));
  await page.until({ active: "beta", focus: "card:beta" });
  await page.key("ContextMenu");
  await page.shown(".context-menu");
  await page.key("Escape");
  await page.until({ active: "beta", focus: "card:beta" });
  assert.equal(await page.run(() => document.querySelectorAll(".context-menu").length), 0);
});

test("the arrow keys stay in an open menu", {}, async page => {
  await page.key("ContextMenu");
  await page.shown(".context-menu");
  const chosen = () => page.run(() => document.activeElement.closest(".context-menu") ? document.activeElement.textContent : null);
  const first = await chosen();
  await page.key("ArrowDown");
  const second = await chosen();
  assert(first && second && first !== second, `The menu went from ${first} to ${second}`);
  await page.key("ArrowUp");
  assert.equal(await chosen(), first);
  await page.settle();
  await page.until({ active: "alpha" });
});

test("Enter never opens a result of the previous search", {}, async page => {
  await page.key("f");
  await page.type("o");
  await page.until({ globalStatus: "3 results" });
  await page.hold("search_index:ok");
  await page.type("k");
  await page.key("Enter");
  await page.waiting("search_index:ok");
  await page.settle();
  await page.until({ active: "alpha", focus: "global-search" });
  await page.release("search_index:ok");
  await page.until({ globalSelected: "ok-one.txt" });
  await page.key("Enter");
  await page.until({ active: "beta", path: "Folder", focus: "files" });
});

const noRclone = () => {
  window.found = false;
  window.fake.replies.check_prerequisites = () => [{ key: "rclone", label: "rclone", ready: window.found, detail: "Not installed", helpUrl: "" }];
};
test("without rclone, the start waits and then goes on by itself", { before: noRclone, ready: { focus: "BUTTON" } }, async page => {
  await page.shown(".modal-dialog", "Prepare Mountlet");
  assert.equal(await page.count("list_remotes"), 0);
  await page.run(() => { window.found = true; });
  await page.until({ rows: root("alpha"), focus: "card:alpha" });
  assert.equal(await page.count("quit_app"), 0);
});

test("without rclone, closing the question ends the app", { before: noRclone, ready: { focus: "BUTTON" } }, async page => {
  await page.press(".modal-dialog", "Close");
  await page.called("quit_app");
  assert.equal(await page.count("list_remotes"), 0);
});

const failedStart = () => window.fake.fail("list_remotes:", { kind: null, message: "The list is damaged." });
test("a failed start explains itself", { before: failedStart, ready: { focus: "BUTTON" } }, async page => {
  await page.shown(".modal-dialog", "The list is damaged.");
});

const lateLicense = () => {
  const status = { ...window.fake.replies.license_status(), state: "expired", licenseKey: "MNT-1" };
  window.fake.replies.license_status = () => status;
  window.fake.hold("license_status:");
  const { setTimeout } = window; // The app waits 15 seconds for the license.
  window.setTimeout = (run, delay, ...rest) => setTimeout(run, delay === 15000 ? 50 : delay, ...rest);
};
test("a license reply after its time limit does not lock the app", { before: lateLicense }, async page => {
  await page.release("license_status:");
  await page.settle();
  await page.click(card("beta"));
  await page.menu("Mount", "Mount all");
  await page.called("toggle_mount");
  assert.equal(await page.run(() => document.querySelectorAll(".license-lock-banner").length), 0);
});

test("commands of the tray reach the page and the right remote", {}, async page => {
  await page.run(() => window.fake.deliver("tray-command", "remote-action:select:beta"));
  await page.until({ active: "beta", rows: root("beta") });
  await page.run(() => window.fake.deliver("tray-command", "remote-action:select:unknown:id"));
  await page.run(() => window.fake.deliver("tray-command", "license"));
  await page.shown(".license-form");
  await page.until({ active: "beta" });
});

test("the sort menu sorts, and closes on a click beside it", {}, async page => {
  const order = () => page.run(() => [...document.querySelectorAll(".remote-card")].map(item => item.dataset.remoteId).join());
  await page.click('.icon-button[title="Sort remotes"]');
  await page.press(".context-menu", "Reverse order");
  assert.equal(await order(), "gamma,beta,alpha");
  await page.click('.icon-button[title="Sort remotes"]');
  await page.shown(".context-menu", "Registration time");
  await page.click(".browser-title");
  assert.equal(await page.run(() => document.querySelectorAll(".context-menu, .sort-popup").length), 0);
  assert.equal(await order(), "gamma,beta,alpha");
});

// The replies that the forms for remotes need. `saves` holds what was saved or created.
const forms = () => {
  const saves = window.saves = [];
  const fields = { client_id: "", client_secret: "", scope: "drive", team_drive: "", mountlet_google_account: "", config_is_local: "true" };
  Object.assign(window.fake.replies, {
    drive_oauth_sources: () => [], oauth_client_availability: () => ({}), ensure_google_pair: ({ remoteId }) => [remoteId],
    oauth_port_status: () => ({ available: true, owner: "", rclonePid: null }),
    load_remote_config: () => ({ id: "alpha", alias: "Alpha", provider: "drive", providerLabel: "Drive", mountPath: "", remotePath: "", mountFlags: "", autoMount: null, fields, secretFields: ["client_secret"], oauthClient: "reuse:deleted", googleSharedClient: null }),
    save_remote_config: ({ request }) => { saves.push(request); return "alpha"; },
    create_remote: ({ request }) => { saves.push(request); return "beta"; },
  });
};
const fill = (page, label, value) => page.run((name, text) => {
  const row = [...document.querySelectorAll(".remote-config-dialog .settings-row")].find(item => !item.hidden && item.querySelector(".settings-label")?.textContent === name);
  const field = row.querySelector("input, select");
  field.value = text;
  for (const type of ["input", "change"]) field.dispatchEvent(new Event(type, { bubbles: true }));
}, label, value);
const submitForm = page => page.run(() => document.querySelector(".remote-config-dialog .dialog-actions .primary").click());

test("a remote can be renamed after the source of its OAuth client was deleted", { before: forms }, async page => {
  await page.run(() => window.fake.deliver("tray-command", "remote-action:config:alpha"));
  await page.shown(".remote-config-dialog", "Alpha settings");
  await fill(page, "Remote name", "Work");
  await submitForm(page);
  await page.called("save_remote_config");
  const [request] = await page.run(() => window.saves);
  assert.equal(request.alias, "Work");
  assert.equal(request.oauthClient, "reuse:deleted");
  assert.equal(request.fields.scope, "drive");
});

test("a new Amazon remote does not get the hidden address of another service", { before: forms }, async page => {
  await page.menu("Mount", "Add remote");
  await page.shown(".remote-config-dialog", "Add remote");
  await fill(page, "Provider", "s3");
  await fill(page, "S3 provider", "Minio");
  await fill(page, "Endpoint", "http://nas.local:9000");
  await fill(page, "S3 provider", "AWS");
  await fill(page, "Remote name", "Archive");
  await submitForm(page);
  await page.called("create_remote");
  const [request] = await page.run(() => window.saves);
  assert.deepEqual([request.provider, request.fields.provider, request.fields.endpoint], ["s3", "AWS", ""]);
});

test("a remote that was created while its form closed is shown", { before: forms }, async page => {
  await page.menu("Mount", "Add remote");
  await page.shown(".remote-config-dialog", "Add remote");
  await fill(page, "Provider", "koofr");
  await fill(page, "Remote name", "New");
  await page.hold("create_remote:");
  await submitForm(page);
  await page.waiting("create_remote:");
  await page.key("Escape");
  await page.settle();
  await page.release("create_remote:");
  await page.until({ active: "beta" });
});

test("the form for adding a remote opens once and ends its checks of the port", { before: forms }, async page => {
  await page.run(() => { for (let count = 0; count < 2; count += 1) document.querySelector("#main-footer .icon-button").click(); });
  await page.shown(".remote-config-dialog", "Add remote");
  await page.settle();
  assert.equal(await page.run(() => document.querySelectorAll(".remote-config-dialog").length), 1);
  await page.run(() => window.fake.deliver("tray-command", "about"));
  await page.shown(".modal-dialog h2", "Mountlet");
  await page.settle();
  const before = await page.count("oauth_port_status");
  await pause(1700);
  assert.equal(await page.count("oauth_port_status"), before);
});

test("browser window: a delayed remote list does not bring back an older selection", detached, async page => {
  await page.hold("list_remotes:");
  await page.run(() => window.fake.deliver("browser-state", { remoteId: "gamma", path: "" }));
  await page.waiting("list_remotes:");
  await page.run(() => window.fake.deliver("browser-state", { remoteId: "alpha", path: "" }));
  await page.until({ title: "Alpha (Drive)", rows: root("alpha") });
  await page.release("list_remotes:");
  await page.settle();
  await page.until({ title: "Alpha (Drive)", rows: root("alpha") });
});

function card(id) { return `.remote-card[data-remote-id="${id}"] .remote-name`; }

// Browser control ---------------------------------------------------------
const types = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml", ".png": "image/png" };
const server = createServer((request, response) => {
  const path = resolve(dist, `.${decodeURIComponent(new URL(request.url, "http://localhost").pathname).replace(/\/$/, "/index.html")}`);
  if (!path.startsWith(dist) || !existsSync(path)) { response.writeHead(404).end(); return; }
  response.writeHead(200, { "content-type": types[extname(path)] ?? "application/octet-stream" }).end(readFileSync(path));
});

class Connection {
  constructor(socket) {
    this.socket = socket; this.next = 1; this.pending = new Map(); this.errors = new Map();
    socket.addEventListener("message", ({ data }) => {
      const message = JSON.parse(data);
      if (message.method === "Runtime.exceptionThrown") {
        const details = message.params.exceptionDetails;
        this.errors.set(message.sessionId, [...(this.errors.get(message.sessionId) ?? []), details.exception?.description ?? details.text]);
      }
      const waiting = this.pending.get(message.id);
      if (!waiting) return;
      this.pending.delete(message.id);
      if (message.error) waiting.reject(new Error(message.error.message)); else waiting.resolve(message.result);
    });
  }
  send(method, params = {}, sessionId) {
    const id = this.next++;
    this.socket.send(JSON.stringify({ id, method, params, sessionId }));
    return new Promise((resolve, reject) => this.pending.set(id, { resolve, reject }));
  }
}

const KEYS = { ContextMenu: [93], Enter: [13, "\r"], Escape: [27], Backspace: [8], Home: [36], End: [35], ArrowLeft: [37], ArrowUp: [38], ArrowRight: [39], ArrowDown: [40], F2: [113] };
const pause = milliseconds => new Promise(done => setTimeout(done, milliseconds));

class Page {
  constructor(connection, session) { this.connection = connection; this.session = session; }
  send(method, params) { return this.connection.send(method, params, this.session); }
  async run(action, ...args) {
    const { result, exceptionDetails } = await this.send("Runtime.evaluate", {
      expression: `(${action})(...${JSON.stringify(args)})`, awaitPromise: true, returnByValue: true,
    });
    if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
    return result.value;
  }
  state() { return this.run(visibleState); }
  /** Waits for the visible state to contain the expected values. */
  async until(expected, milliseconds = 4000) {
    const deadline = Date.now() + milliseconds;
    for (;;) {
      const state = await this.state();
      const relevant = Object.fromEntries(Object.keys(expected).map(key => [key, state[key]]));
      try { assert.deepEqual(relevant, expected); return; }
      catch (error) { if (Date.now() > deadline) throw error; }
      await pause(15);
    }
  }
  /** Lets every reply, timer and frame that is already due take effect. */
  async settle() { await pause(200); await this.run(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)))); }
  hold(key) { return this.run(name => window.fake.hold(name), key); }
  release(key) { return this.run(name => window.fake.release(name), key); }
  async waiting(key) {
    for (let attempt = 0; attempt < 200; attempt += 1) {
      if (await this.run(name => window.fake.waiting(name), key)) return;
      await pause(15);
    }
    throw new Error(`${key} was never requested`);
  }
  async hover(selector) {
    const point = await this.run(name => {
      const box = document.querySelector(name).getBoundingClientRect();
      return { x: box.x + Math.min(box.width / 2, 40), y: box.y + box.height / 2 };
    }, selector);
    // Two moves, because hovering is ignored until the pointer really moves.
    await this.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: point.x + 1, y: point.y });
    await this.send("Input.dispatchMouseEvent", { type: "mouseMoved", ...point });
    return point;
  }
  async click(selector) {
    const point = { ...await this.hover(selector), button: "left", clickCount: 1 };
    await this.send("Input.dispatchMouseEvent", { type: "mousePressed", ...point });
    await this.send("Input.dispatchMouseEvent", { type: "mouseReleased", ...point });
  }
  async key(key, modifier) {
    // Other characters have codes of their own: the code of "." means Delete.
    const [code, text] = KEYS[key] ?? [/\w/.test(key) ? key.toUpperCase().charCodeAt(0) : 0, key];
    const event = { key, windowsVirtualKeyCode: code, modifiers: modifier === "Shift" ? 8 : 0 };
    await this.send("Input.dispatchKeyEvent", { type: text ? "keyDown" : "rawKeyDown", text, ...event });
    await this.send("Input.dispatchKeyEvent", { type: "keyUp", ...event });
  }
  async clickAt(x, y) {
    for (const type of ["mousePressed", "mouseReleased"]) await this.send("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: 1 });
  }
  /** Presses the button with this text inside the first match of the selector. */
  press(selector, text) {
    return this.run((name, label) => {
      const button = [...document.querySelectorAll(`${name} button`)].find(item => item.textContent === label || item.dataset.action === label);
      if (!button) throw new Error(`${name} has no button ${label}`);
      button.click();
    }, selector, text);
  }
  async menu(bar, item) {
    await this.press(".menu-bar", bar);
    await this.press(".context-menu", item);
  }
  requests(command) { return this.run(name => window.fake.calls.filter(call => call.command === name).map(call => call.args.request), command); }
  count(command) { return this.run(name => window.fake.calls.filter(call => call.command === name).length, command); }
  async called(command) {
    for (let attempt = 0; attempt < 300; attempt += 1) { if (await this.count(command)) return; await pause(15); }
    throw new Error(`${command} was never called`);
  }
  async shown(selector, text = "") {
    for (let attempt = 0; attempt < 300; attempt += 1) {
      if (await this.run((name, part) => document.querySelector(name)?.textContent.includes(part) ?? false, selector, text)) return;
      await pause(15);
    }
    throw new Error(`${selector} ${text} was never shown`);
  }
  async type(text) { for (const character of text) await this.key(character); }
}

async function runTest(connection, origin, { name, options, body }) {
  // Each test has its own context, so stored paths and queries do not leak.
  const { browserContextId } = await connection.send("Target.createBrowserContext");
  const { targetId } = await connection.send("Target.createTarget", { url: "about:blank", browserContextId, width: 1100, height: 760 });
  const { sessionId } = await connection.send("Target.attachToTarget", { targetId, flatten: true });
  const page = new Page(connection, sessionId);
  try {
    await page.send("Runtime.enable");
    await page.send("Page.enable");
    await page.send("Emulation.setFocusEmulationEnabled", { enabled: true });
    const native = { mode: options.mode, label: options.label ?? "main", state: options.state ?? ["", ""], edits: options.edits ?? false };
    await page.send("Page.addScriptToEvaluateOnNewDocument", { source: `(${fakeNative})(${JSON.stringify(native)});(${options.before ?? (() => {})})()` });
    await page.send("Page.navigate", { url: `${origin}/${options.query ?? ""}` });
    // Startup ends by restoring the focus; input before that would race it.
    const ready = options.ready ?? (options.mode === "multiple" && !options.query ? { active: "alpha", focus: "card:alpha" }
      : options.query ? { focus: "files" } : { rows: root("alpha"), focus: "card:alpha" });
    // Loading is slow while the gate compiles. A real stall reports its place.
    await page.until(ready, 15000).catch(async error => {
      const calls = await page.run(() => window.fake?.calls.map(call => call.command) ?? "no page").catch(String);
      throw new Error(`Startup did not finish. Native calls so far: ${calls}\n${error.message}`);
    });
    await body(page);
    const errors = connection.errors.get(sessionId) ?? [];
    assert.deepEqual(errors, [], "The page reported errors");
    return null;
  } catch (error) {
    return `${name}\n${error.message}`;
  } finally {
    await connection.send("Target.disposeBrowserContext", { browserContextId }).catch(() => undefined);
  }
}

if (!chromePath) throw new Error("Chrome or Chromium is required; set CHROME to its path");
if (!existsSync(join(dist, "index.html"))) throw new Error("Run npm run build first");
const profile = mkdtempSync(join(tmpdir(), "mountlet-preview-"));
const chrome = spawn(chromePath, [
  "--headless=new", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "--no-first-run", "--disable-extensions",
  "--disable-background-networking", "--disable-component-update", "--disable-sync", "--mute-audio", "about:blank",
], { stdio: ["ignore", "ignore", "pipe"] });
const closed = new Promise(done => chrome.on("close", done));
try {
  await new Promise(done => server.listen(0, "127.0.0.1", done));
  const endpoint = await new Promise((done, failed) => {
    let output = "";
    chrome.on("close", () => failed(new Error(`Chrome did not start\n${output}`)));
    chrome.stderr.on("data", chunk => {
      output += chunk;
      const match = /DevTools listening on (ws:\S+)/.exec(output);
      if (match) done(match[1]);
    });
  });
  const socket = new WebSocket(endpoint);
  await new Promise((done, failed) => { socket.addEventListener("open", done); socket.addEventListener("error", failed); });
  const connection = new Connection(socket);
  const origin = `http://127.0.0.1:${server.address().port}`;
  const selected = tests.filter(({ name }) => !process.argv[2] || name.includes(process.argv[2]));
  assert(selected.length, "No test has that name");
  const failures = [];
  const waiting = [...selected];
  await Promise.all(Array.from({ length: 5 }, async () => {
    for (let item = waiting.shift(); item; item = waiting.shift()) {
      const failure = await runTest(connection, origin, item);
      if (failure) failures.push(failure);
    }
  }));
  for (const failure of failures) console.error(`FAIL ${failure}\n`);
  if (failures.length) process.exitCode = 1;
  else console.log(`Preview checks passed: ${selected.length} scenarios.`);
  socket.close();
} finally {
  server.close();
  chrome.kill();
  await closed;
  rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
}
