// The entry of both windows. The files with listeners for the whole page are named here, so
// that they run even if nothing else imports them. No other file imports this one.

import { startupSmokeEnabled } from "./backend.ts";
import { showError } from "./dialogs.ts";
import "./focus.ts";
import "./keyboard.ts";
import { isBrowserWindow } from "./settings_state.ts";
import { start } from "./startup.ts";
import { runStartupSmoke } from "./startup_smoke.ts";
import "./style.css";
import "./window_size.ts";

async function run(): Promise<void> {
  if (await startupSmokeEnabled() && !isBrowserWindow) await runStartupSmoke();
  else await start();
}

run().catch(error => showError("Start Mountlet", error));
