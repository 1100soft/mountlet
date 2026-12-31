// Signing in to a remote, and showing on its card and in its browser that it needs that.
//
// Both windows show the same remotes, so a result is also sent to the other window.

import { cancelBrowserSignIn, configWizardStep, emitRemoteAttention, emitRemoteAuthenticated, ensureGooglePair, loadRemoteConfig, reauthenticateRemote, type RemoteAttention } from "./backend.ts";
import { refreshFolder } from "./browser_navigation.ts";
import { applyBrowserFolderView } from "./browser_pane.ts";
import { browserState } from "./browser_state.ts";
import { promptWizardOption, showError } from "./dialogs.ts";
import { element } from "./dom.ts";
import { textButton } from "./form_fields.ts";
import { fileListHasFocus } from "./focus.ts";
import { describeRemoteFailure, isCanceledSignIn, SIGN_IN_REQUIRED } from "./remote_auth.ts";
import { renderRemoteList } from "./remote_list.ts";
import { cardServices, clearRemoteProblems, reloadRemotes, remoteById, remoteState } from "./remote_state.ts";
import { isBrowserWindow, preferences } from "./settings_state.ts";

/** Remotes with a sign-in that has not ended. */
const pending = new Set<string>();

/** How many calls may open the web browser now. The other window hears of it too. */
let browserSignIns = 0;

/** Says that the sign-in goes on in the web browser, if this window has started it. */
export function browserSignInStarted(): void {
  if (!browserSignIns || document.querySelector(".browser-auth-notice")) return;
  const notice = element("div", "browser-auth-notice");
  notice.setAttribute("role", "status");
  const cancel = textButton("Cancel sign-in", () => {
    cancel.disabled = true;
    void cancelBrowserSignIn().catch(error => showError("Cancel sign-in", error));
  });
  // rclone does not notice when the page shows an error or is closed.
  notice.append(element("p", "", "A browser window was opened to sign in. Finish there, then return here. If the page shows an error or was closed, cancel here."), cancel);
  document.body.append(notice);
}

async function mayOpenBrowser<T>(operation: () => Promise<T>): Promise<T> {
  browserSignIns += 1;
  try { return await operation(); }
  finally {
    browserSignIns -= 1;
    document.querySelector(".browser-auth-notice")?.remove();
  }
}

/** The answer to a question of rclone that the user need not decide, or `null`. */
function knownAnswer(name: string, type: string, help: string, localAuth: boolean | undefined): string | null {
  if (name === "config_is_local") return localAuth === false ? "false" : "true";
  if (name === "config_shared_client_id") return "true";
  if (name === "config_edit_advanced" || name === "edit_advanced") return "false";
  const text = `${name} ${help}`.toLocaleLowerCase();
  const isWarning = name.toLocaleLowerCase().includes("warning") || text.startsWith("warning") || text.includes(" important ");
  return type === "bool" && isWarning ? "true" : null;
}

/** Goes through rclone's questions for a remote. Resolves to false if the user cancels. */
export async function runRemoteConfigWizard(remoteId: string, localAuth?: boolean): Promise<boolean> {
  let state = "";
  let result = "";
  for (let count = 0; count < 64; count += 1) {
    let step;
    try { step = await mayOpenBrowser(() => configWizardStep(remoteId, state, result, localAuth)); }
    catch (error) {
      if (isCanceledSignIn(error)) return false;
      throw error;
    }
    if (step.error) throw step.error;
    if (!step.state) return true;
    state = step.state;
    const { option } = step;
    const name = String(option.Name ?? "");
    const type = String(option.Type ?? "").toLocaleLowerCase();
    const help = String(option.Help ?? "").trim();
    let answer = knownAnswer(name, type, help, localAuth);
    if (answer === null) {
      const examples = Array.isArray(option.Examples) ? option.Examples as Array<Record<string, unknown>> : [];
      const choices = type === "bool" ? [{ value: "true", label: "Yes" }, { value: "false", label: "No" }]
        : option.Exclusive ? examples.map(example => ({ value: String(example.Value ?? ""), label: String(example.Help ?? example.Value ?? "").trim().split("\n")[0] }))
          : [];
      const title = name.replace(/^config_/, "").replaceAll("_", " ") || "Remote configuration";
      const defaultValue = String(option.DefaultStr ?? option.Default ?? step.result ?? "");
      answer = await promptWizardOption(title, help || "Enter the value requested by rclone.", defaultValue, Boolean(option.IsPassword), choices);
      if (answer === null) return false;
    }
    result = answer;
  }
  throw new Error("rclone returned too many configuration questions");
}

/** Resolves to false if it failed or was canceled. The failure is then shown on the remote. */
export async function signInToRemote(remoteId: string): Promise<boolean> {
  if (pending.has(remoteId)) return false;
  pending.add(remoteId);
  try {
    let ids = [remoteId];
    if (remoteById(remoteId)?.provider === "iclouddrive") {
      if (!await runRemoteConfigWizard(remoteId)) return false;
      await reloadRemotes();
      const remote = remoteById(remoteId);
      // One sign-in is enough for all services of an iCloud account.
      if (remote) ids = [remoteId, ...cardServices(remote).map(service => service.id)];
    } else {
      await mayOpenBrowser(() => reauthenticateRemote(remoteId));
    }
    remotesAuthenticated(ids);
    void emitRemoteAuthenticated(ids).catch(console.error);
    return true;
  } catch (error) {
    const failure = describeRemoteFailure(error);
    if (!failure.silent) {
      const attention = {
        remoteId,
        failure: { kind: failure.signIn ? SIGN_IN_REQUIRED : null, message: failure.message },
        signInAttempt: true,
      };
      applyRemoteAttention(attention);
      void emitRemoteAttention(attention).catch(console.error);
    }
    return false;
  } finally { pending.delete(remoteId); }
}

export async function signInFromMenu(remoteId: string): Promise<void> {
  if (await signInToRemote(remoteId) && browserState.remoteId === remoteId) await refreshFolder();
}

export function remotesAuthenticated(remoteIds: readonly string[]): void {
  remoteIds.forEach(clearRemoteProblems);
  renderRemoteList();
}

/** Shows a problem that was found in the background or in the other window. */
export function applyRemoteAttention(attention: RemoteAttention): void {
  const failure = describeRemoteFailure(attention.failure);
  if (failure.silent) return;
  remoteState.errors.set(attention.remoteId, failure.message);
  if (failure.signIn || attention.signInAttempt) remoteState.needSignIn.add(attention.remoteId);
  if (attention.signInAttempt) remoteState.signInFailures.set(attention.remoteId, failure.message);
  if (attention.remoteId === browserState.remoteId) {
    browserState.error = failure.message;
    if (isBrowserWindow || preferences.mode === "single") applyBrowserFolderView({ keepFocus: fileListHasFocus(), reveal: false });
  }
  renderRemoteList();
}

/** Signs in to a service that was added but not set up. Resolves to false if the user cancels. */
export async function setUpService(remoteId: string): Promise<boolean> {
  const settings = await loadRemoteConfig(remoteId);
  if (!await runRemoteConfigWizard(remoteId, settings.fields.config_is_local !== "false")) return false;
  await reloadRemotes();
  return true;
}

/** Makes sure that Drive and Photos of a Google account both exist, and can sign in to them. */
export async function prepareGoogleAccount(remoteId: string, authenticate = false): Promise<void> {
  const ids = await ensureGooglePair(remoteId);
  await reloadRemotes();
  renderRemoteList();
  if (!authenticate) return;
  for (const id of ids) {
    if (remoteById(id)?.configured !== false) continue;
    try { if (!await setUpService(id)) break; }
    catch (error) { await showError("Google sign-in", error); }
  }
}
