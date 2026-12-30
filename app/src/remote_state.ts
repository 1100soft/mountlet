// The configured remotes, which of them is chosen, and what is going on with each.
//
// Views read `remoteState` directly and change it through the functions here, or with
// one plain assignment. Nothing here renders: the caller does that after its change.

import { sameRemoteCard } from "./google_remotes.ts";
import type { Remote } from "./model.ts";

export const remoteState = {
  /** In the order of the list. Replaced as a whole, never changed in place. */
  all: [] as readonly Remote[],
  /** ID of the remote that the person chose. A preview does not change it. */
  active: "",
  /** ID of the remote that the browser shows or is about to show, also as a preview. */
  target: "",
  /** What is shown on a card after a failure. */
  errors: new Map<string, string>(),
  needSignIn: new Set<string>(),
  signInFailures: new Map<string, string>(),
  /** Remotes that are being mounted or released. */
  pendingMounts: new Set<string>(),
  /** IDs in the order of `rclone.conf`. */
  registrationOrder: [] as readonly string[],
  sortMode: "manual",
  sortReverse: false,
};

export function remoteById(id: string | undefined): Remote | undefined {
  return remoteState.all.find(remote => remote.id === id);
}

/** Whether a card stands for this remote. One card can hold two services. */
export function isOnCard(card: Remote | undefined, id: string): boolean {
  return sameRemoteCard(card, remoteById(id));
}

export function updateRemote(id: string, change: Partial<Remote>): void {
  remoteState.all = remoteState.all.map(remote => remote.id === id ? { ...remote, ...change } : remote);
}

export function clearRemoteProblems(id: string): void {
  remoteState.needSignIn.delete(id);
  remoteState.signInFailures.delete(id);
  remoteState.errors.delete(id);
}
