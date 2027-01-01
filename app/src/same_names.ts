// The question when files arrive in a folder that already has files with these names.

import type { SameName } from "./backend.ts";
import { chooseOwned } from "./dialogs.ts";
import { remoteById } from "./remote_state.ts";

const NAMES_SHOWN = 5;

/** The names in a sentence, without filling the screen. */
export function nameList(names: readonly string[]): string {
  const hidden = names.length - NAMES_SHOWN;
  return names.slice(0, NAMES_SHOWN).join(", ") + (hidden > 0 ? ` and ${hidden} more` : "");
}

/**
 * Runs `bringIn`, and asks if it reports names that are taken. One answer is for all of
 * them. Resolves to false if the user canceled, and then nothing has changed.
 */
export async function askAboutSameNames(remoteId: string, folder: string, bringIn: (sameName: SameName) => Promise<string[]>): Promise<boolean> {
  const taken = await bringIn("ask");
  if (!taken.length) return true;
  const place = [remoteById(remoteId)?.name ?? remoteId, folder].filter(Boolean).join("/");
  const choice = await chooseOwned("Already exists", `${place} already has ${nameList(taken)}.`, ["overwrite", "Overwrite"], ["keep_both", "Keep both"]);
  if (!choice) return false;
  await bringIn(choice);
  return true;
}
