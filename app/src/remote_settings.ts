// Adding, changing and deleting remotes: what happens around the two forms.

import { openAddRemoteDialog } from "./add_remote_dialog.ts";
import { deleteRemote, loadRemoteConfig, saveRemoteConfig, toggleRemoteMount, type RemoteConfigData, type SaveRemoteConfigRequest } from "./backend.ts";
import { selectRemote } from "./browser_navigation.ts";
import { browserState, showNoRemote } from "./browser_state.ts";
import { confirmOwned, confirmWithOption, showError } from "./dialogs.ts";
import { openGoogleAccountDialog } from "./google_account_dialog.ts";
import { isGoogle } from "./google_remotes.ts";
import type { Remote } from "./model.ts";
import { settleOfflineEdits } from "./offline_files.ts";
import { render } from "./page.ts";
import { authenticationFieldChanged, OAUTH_REMOTE_TYPES } from "./remote_auth.ts";
import { renderRemoteList } from "./remote_list.ts";
import { changeRemoteMount } from "./remote_mount.ts";
import { prepareGoogleAccount, runRemoteConfigWizard } from "./remote_sign_in.ts";
import { cardServices, reloadRemotes, remoteById, remoteState } from "./remote_state.ts";
import { finishTutorial, hideTutorial, startTutorial, tutorialIsActive } from "./tutorial.ts";

/** Fields that decide to which account or server a remote belongs. A change needs a new sign-in. */
const AUTH_FIELDS: Record<string, readonly string[]> = {
  drive: ["client_id", "client_secret", "scope"], gphotos: ["client_id", "client_secret", "read_only"],
  onedrive: ["region", "drive_id", "drive_type"], s3: ["provider", "region", "env_auth", "endpoint", "access_key_id", "secret_access_key", "session_token"],
  webdav: ["url", "vendor", "user", "pass", "bearer_token"], koofr: ["provider", "user", "password"],
  protondrive: ["username", "password", "2fa", "otp_secret_key", "mailbox_password"], iclouddrive: ["service", "apple_id", "password", "trust_token", "cookies"],
  mega: ["user", "pass", "2fa"],
};
const OAUTH_FIELDS = ["client_id", "client_secret", "config_is_local", "team_drive"];

function authenticationChanged(previous: RemoteConfigData, request: SaveRemoteConfigRequest, moreFields: readonly string[] = []): boolean {
  const hasOAuth = OAUTH_REMOTE_TYPES.has(previous.provider);
  if (hasOAuth && request.oauthClient !== previous.oauthClient) return true;
  const fields = new Set([...(AUTH_FIELDS[previous.provider] ?? []), ...(hasOAuth ? OAUTH_FIELDS : []), ...moreFields]);
  return Object.entries(request.fields).some(([key, value]) => {
    // The form also sends these fields when they do not apply.
    if (hasOAuth && request.oauthClient !== "custom" && (key === "client_id" || key === "client_secret")) return false;
    return fields.has(key) && authenticationFieldChanged(value, previous.fields[key] ?? "", previous.secretFields.includes(key));
  });
}

interface SettingsChange { request: SaveRemoteConfigRequest; signIn: boolean; remount: boolean }

/**
 * Saves the changes and resolves to the new IDs. A mounted drive is released before and
 * mounted again after, also if saving fails.
 */
async function saveChanges(changes: readonly SettingsChange[]): Promise<string[]> {
  const released = new Set<string>();
  const ids: string[] = [];
  try {
    for (const { request, remount } of changes) if (remount) {
      await toggleRemoteMount(request.remoteId);
      released.add(request.remoteId);
    }
    for (const { request, signIn } of changes) {
      const id = await saveRemoteConfig(request);
      ids.push(id);
      const remount = released.delete(request.remoteId);
      if (remount) released.add(id);
      if (signIn) await runRemoteConfigWizard(id, request.fields.config_is_local !== "false");
      if (remount) { released.delete(id); await toggleRemoteMount(id); }
    }
  } catch (error) {
    for (const id of released) await toggleRemoteMount(id).catch(() => undefined);
    await reloadRemotes().catch(() => undefined);
    renderRemoteList();
    throw error;
  }
  await reloadRemotes();
  renderRemoteList();
  return ids;
}

async function deleteRemotes(services: readonly Remote[], question: string): Promise<boolean> {
  const answer = await confirmWithOption("Delete remote?", question, "Delete", "Also delete its offline files from this computer");
  if (!answer) return false;
  // While the remotes can still be synced.
  if (answer.checked) for (const service of services) if (!await settleOfflineEdits(service.id, null, true)) return false;
  // Unmount all members before deleting any config, so a failed unmount
  // cannot leave half of the account's settings removed.
  for (const service of services) if (remoteById(service.id)?.mounted) await toggleRemoteMount(service.id);
  for (const service of services) await deleteRemote(service.id, answer.checked);
  await reloadRemotes();
  showNoRemote();
  render();
  if (remoteState.all[0]) await selectRemote(remoteState.all[0].id);
  return true;
}

export async function showRemoteConfig(remote: Remote): Promise<void> {
  if (isGoogle(remote)) {
    try { await prepareGoogleAccount(remote.id); }
    catch (error) { await showError("Google setup", error); return; }
    remote = remoteById(remote.id) ?? remote;
    if (cardServices(remote).length > 1) { await editGoogleAccount(remote); return; }
  }
  await editRemote(remote);
}

async function editGoogleAccount(remote: Remote): Promise<void> {
  const services = cardServices(remote);
  try {
    const configs = await Promise.all(services.map(service => loadRemoteConfig(service.id)));
    const selected = await openGoogleAccountDialog(configs, {
      async save(requests) {
        const changes = requests.map(request => {
          const previous = configs.find(config => config.id === request.remoteId)!;
          const signIn = authenticationChanged(previous, request, ["mountlet_google_account"]);
          const changed = signIn || request.alias !== previous.alias || request.mountPath !== previous.mountPath
            || request.remotePath !== previous.remotePath || request.mountFlags !== previous.mountFlags
            || Object.entries(request.fields).some(([key, value]) => value !== previous.fields[key]);
          return { request, signIn, remount: changed && Boolean(remoteById(request.remoteId)?.mounted) };
        });
        if (changes.some(change => change.signIn) && !await confirmOwned("Authentication changed", "Save and sign in to the changed Google services?", "Continue")) return null;
        if (changes.some(change => change.remount) && !await confirmOwned("Remount remote?", "Unmount, save, and mount the changed Google services again?", "Continue")) return null;
        const ids = await saveChanges(changes);
        return ids[changes.findIndex(change => change.request.remoteId === remote.id)] ?? remote.id;
      },
      remove: () => deleteRemotes(services, "Remove this Google account's Drive and Photos from Mountlet? Cloud files are not deleted."),
    });
    if (selected) await selectRemote(selected);
  } catch (error) { await showError("Google settings", error); }
}

const flagSet = (flags: string) => flags.split(/\s+/).filter(Boolean).sort().join(" ");

async function editRemote(remote: Remote): Promise<void> {
  let config: RemoteConfigData;
  try { config = await loadRemoteConfig(remote.id); } catch (error) { await showError("Remote settings", error); return; }
  const result = await openAddRemoteDialog({ edit: {
    config,
    async save(request) {
      if (OAUTH_REMOTE_TYPES.has(config.provider) && request.oauthClient === "custom" && !request.fields.client_id?.trim()) throw new Error("Enter a custom client ID.");
      const mountChanged = request.alias.trim() !== config.alias || request.mountPath.trim() !== config.mountPath
        || request.remotePath.trim().replace(/^\/+|\/+$/g, "") !== config.remotePath
        || flagSet(request.mountFlags) !== flagSet(config.mountFlags);
      const signIn = authenticationChanged(config, request);
      if (signIn && !await confirmOwned("Authentication changed", "Save and reauthenticate this remote?", "Continue")) return null;
      const remount = Boolean(remoteById(remote.id)?.mounted) && (mountChanged || signIn);
      if (remount && !await confirmOwned("Remount remote?", "Unmount, save, and mount this remote again?", "Continue")) return null;
      const [id] = await saveChanges([{ request, signIn, remount }]);
      return id;
    },
    remove: () => deleteRemotes(cardServices(remote), remote.googleGroup
      ? "Remove both services for this account from Mountlet? Cloud files are not deleted."
      : "Remove this remote from Mountlet? Cloud files are not deleted."),
  } });
  if (result && result !== "external") await selectRemote(result.remoteId);
}

export function startRemoteTutorial(): void {
  startTutorial(() => void showAddRemote(true));
}

export async function showAddRemote(tutorial = tutorialIsActive()): Promise<void> {
  hideTutorial();
  const result = await openAddRemoteDialog({ tutorial, onTutorialSkip: finishTutorial });
  if (!result) { if (tutorial && tutorialIsActive()) startRemoteTutorial(); return; }
  await reloadRemotes();
  if (result === "external") {
    render();
    if (tutorial) finishTutorial();
    return;
  }
  const { remoteId, provider } = result;
  // So that the selection at the end counts as a new one.
  remoteState.target = "";
  ++browserState.selectionGeneration;
  remoteState.active = browserState.remoteId = remoteId;
  render();
  const created = remoteById(remoteId);
  if (provider === "drive" || provider === "gphotos") await prepareGoogleAccount(remoteId, true).catch(error => showError("Google setup", error));
  else if (OAUTH_REMOTE_TYPES.has(provider)) await runRemoteConfigWizard(remoteId, result.localAuth).catch(error => showError("Authenticate remote", error));
  else if (created) await showRemoteConfig(created);
  await reloadRemotes();
  render();
  if (remoteById(remoteId)) await selectRemote(remoteId);
  if (result.mountAfter && remoteById(remoteId)?.configured !== false) await changeRemoteMount(remoteId);
  if (tutorial) finishTutorial();
}
