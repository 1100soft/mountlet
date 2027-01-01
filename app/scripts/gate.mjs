// Runs every check that a refactoring module must pass before its commit.
//
//   node scripts/gate.mjs                 all steps
//   node scripts/gate.mjs rust-test smoke only these steps (and what they need)
//
// Independent steps run at the same time. Each Cargo step has its own target
// folder because Cargo locks a folder for the length of a build. The first run
// compiles all dependencies; later runs compile only Mountlet.
//
// Website checks are separate on purpose; see AGENTS.md.

import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { availableParallelism, homedir, tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const scripts = dirname(fileURLToPath(import.meta.url));
const appRoot = resolve(scripts, "..");
const tauriRoot = join(appRoot, "src-tauri");
const target = join(tauriRoot, "target");
const standIn = join(scripts, "stand-in-compiler.sh");
const jobs = String(Math.max(2, Math.floor(availableParallelism() / 5)));
const testHome = mkdtempSync(join(tmpdir(), "mountlet-gate-home-"));

// Settings from the developer's shell must not change a result, and a Rust test
// must not find the real configuration.
const environment = Object.fromEntries(Object.entries(process.env)
  .filter(([name]) => !/^(MOUNTLET|RCLONE|XDG_(CONFIG|STATE|DATA|CACHE)_HOME)/.test(name)));
Object.assign(environment, { CARGO_BUILD_JOBS: jobs, CARGO_TERM_COLOR: "never" });

const cargo = (folder, args, extra = {}) => ({
  command: ["cargo", ...args], cwd: tauriRoot,
  env: { CARGO_TARGET_DIR: join(target, folder), ...extra },
});

// Compiles code for another system without its SDK. This finds broken paths,
// imports and types in platform code. It does not link or run anything, so the
// native package workflow is still required at the platform gates.
const foreign = (folder, triple) => {
  const suffix = triple.replaceAll("-", "_");
  return cargo(folder, ["clippy", "--locked", "--all-targets", "--target", triple, "--", "-D", "warnings"],
    Object.fromEntries(["CC", "CXX", "AR", "RC"].map(tool => [`${tool}_${suffix}`, standIn])));
};

const steps = {
  whitespace: { command: ["git", "diff", "--check", "HEAD"], cwd: appRoot },
  frontend: { command: ["npm", "run", "build"], cwd: appRoot },
  // Reads dist/ as well. The IPC contract runs inside the frontend step.
  preview: { command: ["node", join(scripts, "test-preview.mjs")], cwd: appRoot, needs: "frontend" },
  "rust-format": { command: ["cargo", "fmt", "--check"], cwd: tauriRoot },
  "rust-test": cargo("gate-test", ["test", "--locked"], {
    HOME: testHome,
    CARGO_HOME: process.env.CARGO_HOME ?? join(homedir(), ".cargo"),
    RUSTUP_HOME: process.env.RUSTUP_HOME ?? join(homedir(), ".rustup"),
  }),
  "rust-lint": cargo("gate-lint", ["clippy", "--locked", "--all-targets", "--", "-D", "warnings"]),
  windows: foreign("gate-windows", "x86_64-pc-windows-msvc"),
  macos: foreign("gate-macos", "aarch64-apple-darwin"),
  // Embeds dist/, so the frontend has to be complete first.
  "app-build": { ...cargo("gate-app", ["build", "--locked", "--features", "tauri/custom-protocol"]), needs: "frontend" },
  smoke: {
    command: ["node", join(scripts, "run-isolated.mjs"), "smoke", join(target, "gate-app/debug/mountlet")],
    cwd: appRoot, needs: "app-build",
  },
};

function run({ command, cwd, env }) {
  return new Promise(done => {
    const child = spawn(command[0], command.slice(1), { cwd, env: { ...environment, ...env }, stdio: ["ignore", "pipe", "pipe"] });
    let output = "";
    child.stdout.on("data", chunk => { output += chunk; });
    child.stderr.on("data", chunk => { output += chunk; });
    child.on("error", error => done({ ok: false, output: `${output}${error.message}\n` }));
    child.on("close", code => done({ ok: code === 0, output }));
  });
}

const started = new Map();
function runStep(name) {
  if (!started.has(name)) started.set(name, (async () => {
    const step = steps[name];
    if (step.needs && !(await runStep(step.needs))) {
      console.log(`NOT RUN ${name}: ${step.needs} did not pass`);
      return false;
    }
    const begin = Date.now();
    const { ok, output } = await run(step);
    const seconds = ((Date.now() - begin) / 1000).toFixed(0);
    console.log(`${ok ? "pass   " : "FAIL   "} ${name} (${seconds} s)`);
    if (!ok) console.log(output.split("\n").slice(-60).join("\n"));
    for (const line of ok ? output.split("\n") : []) {
      // Totals make a silently shrinking test suite visible.
      if (/^test result: .* [1-9]\d* passed|^Isolated startup|^Real installation|^IPC contract|^Preview checks/.test(line)) console.log(`          ${line}`);
    }
    return ok;
  })());
  return started.get(name);
}

const requested = process.argv.slice(2);
const unknown = requested.filter(name => !(name in steps));
if (unknown.length) {
  console.error(`Unknown step: ${unknown.join(", ")}. Steps: ${Object.keys(steps).join(", ")}`);
  process.exitCode = 2;
} else if (!existsSync(join(appRoot, "node_modules"))) {
  console.error("Run npm ci in app/ first");
  process.exitCode = 2;
} else {
  const results = await Promise.all((requested.length ? requested : Object.keys(steps)).map(runStep));
  const passed = results.every(Boolean);
  console.log(passed ? (requested.length ? "Selected steps passed." : "Gate passed.") : "Gate FAILED.");
  process.exitCode = passed ? 0 : 1;
}
rmSync(testHome, { recursive: true, force: true });
