// The storage usage of each remote, loaded in the background for two remotes at a time.

import { refreshRemoteUsage } from "./backend.ts";
import { renderRemoteList } from "./remote_list.ts";
import { remoteState, updateRemote } from "./remote_state.ts";

const queue = new Set<string>();
let timer = 0;
let active = 0;

export function queueUsageRefresh(remoteId: string): void {
  queue.add(remoteId);
  if (!timer) timer = window.setTimeout(drain, 150);
}

function drain(): void {
  timer = 0;
  // Mounting comes first.
  if (remoteState.pendingMounts.size) { timer = window.setTimeout(drain, 250); return; }
  for (const remoteId of [...queue].slice(0, 2 - active)) {
    queue.delete(remoteId);
    active += 1;
    void refreshRemoteUsage(remoteId)
      .then(updated => { updateRemote(remoteId, updated); renderRemoteList(); })
      .catch(() => undefined)
      .finally(() => {
        active -= 1;
        if (queue.size && !timer) timer = window.setTimeout(drain, 150);
      });
  }
}
