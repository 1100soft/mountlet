// Mounting and releasing remotes as drives, and choosing the service of a card.

import { refreshNativeTrayMenu, requestGoogleService, toggleRemoteMount } from "./backend.ts";
import { selectRemote } from "./browser_navigation.ts";
import { applyBrowserFolderView, renderBrowserOnly } from "./browser_pane.ts";
import { browserState } from "./browser_state.ts";
import { confirmOwned, showError } from "./dialogs.ts";
import { showToast } from "./dom.ts";
import { openLicense } from "./license_gate.ts";
import { licenseLocked } from "./license_state.ts";
import type { Remote } from "./model.ts";
import { canSignIn, describeRemoteFailure } from "./remote_auth.ts";
import { renderRemoteList } from "./remote_list.ts";
import { showRemoteConfig } from "./remote_settings.ts";
import { setUpService, signInToRemote } from "./remote_sign_in.ts";
import { reloadRemotes, remoteById, remoteState, updateRemote } from "./remote_state.ts";
import { isBrowserWindow } from "./settings_state.ts";

/**
 * Mounts the remote, or releases it if it is mounted. Resolves to true if it needs a
 * sign-in first. Unless `interactive` is off, it offers that sign-in and shows errors.
 */
export async function changeRemoteMount(remoteId: string, interactive = true): Promise<boolean> {
  if (licenseLocked()) { void openLicense(); return false; }
  if (remoteState.pendingMounts.has(remoteId)) return false;
  remoteState.pendingMounts.add(remoteId);
  remoteState.errors.delete(remoteId);
  renderRemoteList();
  let signedIn = false;
  let needsSignIn = false;
  try {
    const mounted = await toggleRemoteMount(remoteId);
    updateRemote(remoteId, { mounted });
    renderRemoteList();
    void refreshNativeTrayMenu();
    if (browserState.remoteId === remoteId) renderBrowserOnly();
  } catch (error) {
    const failure = describeRemoteFailure(error);
    if (!failure.silent) remoteState.errors.set(remoteId, failure.message);
    needsSignIn = failure.signIn;
    if (needsSignIn) {
      remoteState.needSignIn.add(remoteId);
      if (browserState.remoteId === remoteId) applyBrowserFolderView({ reveal: false });
      if (interactive) signedIn = await offerSignIn(remoteId);
    } else if (interactive && !failure.silent) await showError("Mount remote", error);
  } finally {
    remoteState.pendingMounts.delete(remoteId);
    renderRemoteList();
  }
  return signedIn ? changeRemoteMount(remoteId, false) : needsSignIn;
}

async function offerSignIn(remoteId: string): Promise<boolean> {
  const remote = remoteById(remoteId);
  if (!remote) return false;
  const possible = canSignIn(remote.provider);
  if (!await confirmOwned("Sign in required", `${remote.name} (${remote.providerLabel}) needs to be signed in.`, possible ? "Sign in" : "Settings")) return false;
  if (possible) return signInToRemote(remoteId);
  await showRemoteConfig(remote);
  return false;
}

/** Reads again which remotes exist and which are mounted. */
export async function refreshRemoteStatus(): Promise<void> {
  await reloadRemotes();
  renderRemoteList();
  if (!isBrowserWindow) void refreshNativeTrayMenu();
}

export async function setAllMounted(mounted: boolean): Promise<void> {
  // Tray menus and another Mountlet window can leave this renderer's status
  // snapshot stale. Refresh actual mount points before issuing toggle commands.
  await refreshRemoteStatus();
  const waiting: string[] = [];
  for (const remote of remoteState.all) {
    if (remote.mounted !== mounted && await changeRemoteMount(remote.id)) waiting.push(remote.name);
  }
  if (waiting.length === 1) showToast(`${waiting[0]} needs to be signed in.`);
  else if (waiting.length > 1) showToast(`${waiting.length} remotes need to be signed in.`);
}

/** Shows the other service of a card. The main window does it for both windows. */
export async function switchService(remote: Remote): Promise<void> {
  if (isBrowserWindow) { await requestGoogleService(remote.id); return; }
  if (licenseLocked()) return;
  try {
    if (remote.configured === false && !await setUpService(remote.id)) return;
    await selectRemote(remote.id);
    renderRemoteList();
    renderBrowserOnly();
  } catch (error) { await showError("Open service", error); }
}
