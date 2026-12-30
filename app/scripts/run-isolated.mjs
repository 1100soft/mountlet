// Runs a locally built Mountlet where it cannot reach the real installation.
//
//   node scripts/run-isolated.mjs smoke [binary]
//   node scripts/run-isolated.mjs exec <program> [arguments...]
//
// Never launch the app for a check in any other way on a computer that uses
// Mountlet. An empty configuration with the real HOME makes startup cleanup
// release the real mounts, and the fixed instance port raises the live window
// instead of starting the build under test.
//
// The sandbox is an allow-list: it sees the system, the binary and one output
// folder. It has no home folder, network, FUSE device or host process list.
// Linux only; requires bubblewrap, Xvfb and dbus-run-session.

import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, readdirSync, readlinkSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const appRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const HOME = "/home/mountlet-test";
const OUTPUT = "/output";
const BINARY = "/opt/mountlet-test/mountlet";
const SMOKE_SECONDS = 45; // A healthy run takes about 7 seconds.

// Runs inside the sandbox before the requested program. It fails closed: any
// sign of the real computer stops the run before the app can start.
const PREFLIGHT = `
fail() { echo "[isolated] $1" >&2; exit 90; }
[ "$HOME" = "${HOME}" ] || fail "HOME is not the test home"
[ -z "$(ls -A "$HOME")" ] || fail "The test home is not empty"
[ "$(ls /home)" = "mountlet-test" ] || fail "Another home folder is visible"
grep -q ' - fuse' /proc/self/mountinfo && fail "A FUSE mount is visible"
[ -e /dev/fuse ] && fail "The FUSE device is available"
[ "$(tail -n +3 /proc/net/dev | cut -d: -f1 | tr -d ' ')" = "lo" ] || fail "A real network interface is visible"
exec "$@"
`;

function sandboxArguments(binary, output) {
  const argumentsList = ["--unshare-all", "--die-with-parent", "--new-session", "--clearenv"];
  for (const path of ["/usr", "/etc"]) argumentsList.push("--ro-bind", path, path);
  for (const path of ["/bin", "/sbin", "/lib", "/lib64"]) {
    if (!existsSync(path)) continue;
    try {
      argumentsList.push("--symlink", readlinkSync(path), path);
    } catch {
      argumentsList.push("--ro-bind", path, path);
    }
  }
  argumentsList.push("--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp", "--tmpfs", "/run");
  argumentsList.push("--dir", HOME, "--dir", "/run/user/test", "--bind", output, OUTPUT);
  if (binary) argumentsList.push("--ro-bind", binary, BINARY);
  const environment = {
    HOME,
    USER: "mountlet-test",
    PATH: "/usr/bin:/bin",
    LANG: "C.UTF-8",
    XDG_CONFIG_HOME: `${HOME}/.config`,
    XDG_STATE_HOME: `${HOME}/.local/state`,
    XDG_DATA_HOME: `${HOME}/.local/share`,
    XDG_CACHE_HOME: `${HOME}/.cache`,
    XDG_RUNTIME_DIR: "/run/user/test",
    RCLONE_CONFIG: `${HOME}/.config/rclone/rclone.conf`,
    RCLONE_CACHE_DIR: `${HOME}/.cache/rclone`,
    RUST_BACKTRACE: "1",
  };
  for (const [name, value] of Object.entries(environment)) argumentsList.push("--setenv", name, value);
  return [...argumentsList, "--chdir", HOME, "sh", "-c", PREFLIGHT, "preflight"];
}

// The parts of the real installation that a leaking test could disturb: rclone
// mounts, the processes that serve them, and the live app's instance port.
function hostState() {
  const mounts = readFileSync("/proc/self/mountinfo", "utf8").split("\n")
    .filter(line => line.includes(" - fuse.rclone ")).map(line => line.split(" ")[4]).sort();
  const processes = readdirSync("/proc").filter(name => /^\d+$/.test(name)).flatMap(pid => {
    try {
      const parts = readFileSync(`/proc/${pid}/cmdline`, "utf8").split("\0");
      return /(^|\/)rclone$/.test(parts[0]) && parts.includes("mount") ? [Number(pid)] : [];
    } catch {
      return []; // The process ended while the list was read.
    }
  }).sort((left, right) => left - right);
  const instancePort = readFileSync("/proc/net/tcp", "utf8").split("\n")
    .some(line => / 0100007F:BA25 00000000:0000 0A /.test(line));
  return { mounts, processes, instancePort };
}

function requireTools() {
  if (process.platform !== "linux") throw new Error("The isolated runner supports Linux only");
  for (const tool of ["bwrap", "Xvfb", "xvfb-run", "dbus-run-session"]) {
    if (!existsSync(`/usr/bin/${tool}`)) throw new Error(`/usr/bin/${tool} is required`);
  }
}

function checkMarker(path) {
  if (!existsSync(path)) throw new Error("The app exited without completing the startup smoke");
  const result = JSON.parse(readFileSync(path, "utf8"));
  const { version } = JSON.parse(readFileSync(join(appRoot, "package.json"), "utf8"));
  if (result.version !== version) throw new Error(`Expected version ${version}, got ${result.version}`);
  for (const field of ["buildId", "frontendReady", "mainWindowReady", "mainWindowVisible", "remoteStateReady", "behaviorComplete"]) {
    if (!result[field]) throw new Error(`Startup smoke reported ${field} = ${result[field]}`);
  }
  // A remote in an empty home would mean the real configuration leaked in.
  if (result.remoteCount !== 0) throw new Error(`Expected no remotes, got ${result.remoteCount}`);
  return result;
}

async function smoke(binary) {
  if (!existsSync(binary)) throw new Error(`${binary} does not exist; build it with scripts/gate.mjs`);
  const before = hostState();
  const output = mkdtempSync(join(tmpdir(), "mountlet-isolated-"));
  let passed = false;
  try {
    const child = spawn("bwrap", [
      ...sandboxArguments(binary, output),
      "env", `MOUNTLET_STARTUP_SMOKE=${OUTPUT}/startup.json`,
      "dbus-run-session", "--", "xvfb-run", "-a", BINARY,
    ], { stdio: ["ignore", "pipe", "pipe"] });
    let log = "";
    child.stdout.on("data", chunk => { log += chunk; });
    child.stderr.on("data", chunk => { log += chunk; });
    let timedOut = false;
    // Killing bwrap ends the private process namespace and everything in it.
    const timer = setTimeout(() => { timedOut = true; child.kill("SIGKILL"); }, SMOKE_SECONDS * 1000);
    const code = await new Promise((done, failed) => { child.on("error", failed); child.on("close", done); });
    clearTimeout(timer);
    try {
      if (timedOut) throw new Error(`The startup smoke did not finish in ${SMOKE_SECONDS} seconds`);
      if (code !== 0) throw new Error(`The app exited with code ${code}`);
      const result = checkMarker(join(output, "startup.json"));
      console.log(`Isolated startup smoke passed: ${result.behaviorChecks.length} checks, build ${result.buildId}.`);
      passed = true;
    } catch (error) {
      // The empty session has no desktop portal; its warnings hide the cause.
      console.error(log.split("\n").filter(line => !/xdg-desktop-portal|dbus-daemon|^$/.test(line)).join("\n"));
      throw error;
    }
  } finally {
    rmSync(output, { recursive: true, force: true });
    const after = hostState();
    if (JSON.stringify(before) !== JSON.stringify(after)) {
      console.error("The real Mountlet state changed during the run. Check it before running anything else.");
      console.error(JSON.stringify({ before, after }, null, 2));
      process.exitCode = 1;
    } else if (passed) {
      console.log(`Real installation unchanged: ${after.mounts.length} mounts, ${after.processes.length} mount processes, live app ${after.instancePort ? "running" : "not running"}.`);
    }
  }
}

const [mode, ...rest] = process.argv.slice(2);
try {
  requireTools();
  if (mode === "smoke" && rest.length <= 1) {
    await smoke(resolve(rest[0] ?? join(appRoot, "src-tauri/target/debug/mountlet")));
  } else if (mode === "exec" && rest.length > 0) {
    const output = mkdtempSync(join(tmpdir(), "mountlet-isolated-"));
    console.error(`[isolated] ${OUTPUT} is ${output}`);
    process.exitCode = spawnSync("bwrap", [...sandboxArguments(null, output), ...rest], { stdio: "inherit" }).status ?? 1;
  } else {
    console.error("usage: run-isolated.mjs smoke [binary] | exec <program> [arguments...]");
    process.exitCode = 2;
  }
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
}
