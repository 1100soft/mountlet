// Which remotes share one card: the services of one Google account, and iCloud Drive with
// iCloud Photos.

import type { Remote } from "./model.ts";

export function isGoogle(remote: Remote): boolean {
  return remote.provider === "drive" || remote.provider === "gphotos";
}

export function sameRemoteCard(a: Remote | undefined, b: Remote | undefined): boolean {
  if (!a || !b) return false;
  if (a.id === b.id) return true;
  const sameService = (isGoogle(a) && isGoogle(b)) || (a.provider === "iclouddrive" && b.provider === "iclouddrive");
  return sameService && Boolean(a.googleGroup) && a.googleGroup === b.googleGroup;
}

/** One remote for each card, the Drive one if there is one. The native side decides which belong together. */
export function googleCards(remotes: readonly Remote[]): readonly Remote[] {
  const cards: Remote[] = [];
  for (const remote of remotes) {
    const index = cards.findIndex(card => sameRemoteCard(card, remote));
    if (index < 0) cards.push(remote);
    else if (remote.provider === "drive" || remote.providerLabel === "iCloud Drive") cards[index] = remote;
  }
  return cards;
}
