/** Providers that use rclone's browser-based OAuth configuration flow. */
export const OAUTH_REMOTE_TYPES = new Set(["drive", "gphotos", "dropbox", "onedrive", "box", "pcloud"]);

export const OAUTH_CLIENT_OPTIONS = [["mountlet", "Mountlet"], ["rclone", "rclone"], ["custom", "Custom"]] as const;

export function defaultOAuthClient(provider: string, availability: Record<string, boolean>): string {
  return availability[provider] ? "mountlet" : "rclone";
}

export function updateOAuthClientOptions(select: HTMLSelectElement, provider: string, availability: Record<string, boolean>): void {
  for (const option of select.options) {
    const reuse = option.value.startsWith("reuse:");
    option.hidden = reuse && provider !== "drive" && provider !== "gphotos";
    option.disabled = option.hidden || (option.value === "mountlet" && !availability[provider]);
    if (option.value === "mountlet") option.text = availability[provider] ? "Mountlet" : "Mountlet (unavailable)";
  }
}

export function googleAccountValue(value: string): string {
  const account = value.trim();
  return account && !account.includes("@") ? `${account}@gmail.com` : account;
}

/** Password controls use a placeholder for an unchanged stored value. */
const SIGN_IN_MESSAGE = "This remote needs to be signed in.";

function needsSignIn(text: string): boolean {
  if (/invalid global session|missing x-apple-webauth-token cookie/i.test(text)) return true;
  return /needs to be signed in|empty token|rclone config reconnect|invalid.?grant|unauthori[sz]ed|login required|token.*(expired|invalid)|(?:expired|invalid) (?:iCloud )?(?:trust |access |refresh )?token|invalid.?credentials|interaction_required|authentication (?:is )?required/i.test(text);
}

function daemonStatus(text: string): boolean {
  return /daemon exited with error code|daemon timed out|failed to terminate daemon/i.test(text);
}

function usageLine(text: string): boolean {
  const line = text.trim().toLowerCase();
  return line.startsWith("usage:") || line.startsWith("flags:") || line.startsWith("use \"rclone") || line.startsWith("rclone config ") || line.startsWith("rclone [command]") || line.startsWith("-h,") || line.startsWith("--");
}

function plainFailure(message: string): string {
  const text = message.toLowerCase();
  if (text.includes("address already in use")) return "Sign-in is already open in the browser. Finish that, then try again.";
  if (text.includes("doesn't support reconnect") || text.includes("does not support reconnect")) return "This service doesn't use browser sign-in. Change it from its settings instead.";
  if (text.includes("couldn't find type field") || text.includes("could not find type field")) return "This remote has no service type, so it can't be signed in again.";
  if (text.includes("didn't find section") || text.includes("did not find section")) return "This remote is missing from the saved configuration.";
  if (text.includes("couldn't find backend") || text.includes("didn't find backend")) return "This remote's service is not supported.";
  return message;
}

function sharedClientNotice(text: string): boolean {
  return /client_id, which is being retired|making-your-own-client-id|shared google (?:photos|drive) client/i.test(text);
}

/** Turn rclone's log lines into one quiet, actionable result. Notices that do not require a decision are dropped. */
export function describeRemoteFailure(error: unknown): { silent: boolean; signIn: boolean; message: string } {
  const original = (error instanceof Error ? error.message : String(error ?? "")).trim();
  if (!original) return { silent: true, signIn: false, message: "" };
  if (/connection reset by peer|connection refused|network is unreachable|unexpected eof/i.test(original)) {
    return { silent: false, signIn: false, message: "The connection to the cloud service was interrupted. Check your network and try again." };
  }
  if (/incorrect verification code|validate2facode[^\n]*-21669/i.test(original)) {
    return { silent: false, signIn: false, message: "That verification code was incorrect. Try signing in again with a new code." };
  }
  if (/\bHTTP error|returned body:|validate2facode|requestpcs\(/i.test(original)) {
    return needsSignIn(original)
      ? { silent: false, signIn: true, message: SIGN_IN_MESSAGE }
      : { silent: false, signIn: false, message: "The cloud service couldn't complete the request. Try again." };
  }
  const technical = /\d{4}\/\d{2}\/\d{2}[ T]\d{2}:\d{2}:\d{2}|\b(?:NOTICE|INFO|DEBUG|ERROR|CRITICAL):|empty token|rclone config reconnect|making-your-own-client-id|client_id, which is being retired|use "rclone|^\s*usage:|daemon exited with error code|daemon timed out|failed to terminate daemon/i.test(original);
  if (!technical) {
    return needsSignIn(original)
      ? { silent: false, signIn: true, message: SIGN_IN_MESSAGE }
      : { silent: false, signIn: false, message: plainFailure(original) };
  }
  const records = original.split(/(?=\d{4}\/\d{2}\/\d{2}[ T]\d{2}:\d{2}:\d{2})|\n/).map(record => record.trim()).filter(record => record && !usageLine(record) && !daemonStatus(record));
  if (records.some(needsSignIn)) return { silent: false, signIn: true, message: SIGN_IN_MESSAGE };
  const actionable = records
    .map(record => record.replace(/^\d{4}\/\d{2}\/\d{2}[ T]\d{2}:\d{2}:\d{2}\s*/, ""))
    .filter(record => (!/^(?:NOTICE|INFO|DEBUG)\b/i.test(record) || /fatal error:/i.test(record)) && !sharedClientNotice(record))
    .map(record => record.replace(/^(?:CRITICAL|ERROR|NOTICE|INFO|DEBUG):\s*/i, "").replace(/^fatal error:\s*/i, "").trim())
    .filter(record => record && !usageLine(record));
  if (!actionable.length) {
    return daemonStatus(original)
      ? { silent: false, signIn: false, message: "The mount process quit before the drive was available." }
      : { silent: true, signIn: false, message: "" };
  }
  return { silent: false, signIn: false, message: plainFailure(actionable[actionable.length - 1]) };
}

export function authenticationFieldChanged(value: string, previous: string, secret: boolean): boolean {
  if (secret) return Boolean(value && value !== "••••••");
  const normalize = (input: string) => input.trim();
  const next = normalize(value);
  const old = normalize(previous);
  const isFalse = (input: string) => ["", "false"].includes(input.toLowerCase());
  return !(isFalse(next) && isFalse(old)) && next !== old;
}
