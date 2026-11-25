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
  return /needs to be signed in|empty token|rclone config reconnect|invalid.?grant|unauthori[sz]ed|login required|token.*(expired|invalid)/i.test(text);
}

function sharedClientNotice(text: string): boolean {
  return /client_id, which is being retired|making-your-own-client-id|shared google (?:photos|drive) client/i.test(text);
}

/** Turn rclone's log lines into one quiet, actionable result. Notices that do not require a decision are dropped. */
export function describeRemoteFailure(error: unknown): { silent: boolean; signIn: boolean; message: string } {
  const original = (error instanceof Error ? error.message : String(error ?? "")).trim();
  if (!original) return { silent: true, signIn: false, message: "" };
  const technical = /\d{4}\/\d{2}\/\d{2}[ T]\d{2}:\d{2}:\d{2}|\b(?:NOTICE|INFO|DEBUG|ERROR|CRITICAL):|empty token|rclone config reconnect|making-your-own-client-id|client_id, which is being retired/i.test(original);
  if (!technical) {
    return needsSignIn(original)
      ? { silent: false, signIn: true, message: SIGN_IN_MESSAGE }
      : { silent: false, signIn: false, message: original };
  }
  const records = original.split(/(?=\d{4}\/\d{2}\/\d{2}[ T]\d{2}:\d{2}:\d{2})|\n/).map(record => record.trim()).filter(Boolean);
  if (records.some(needsSignIn)) return { silent: false, signIn: true, message: SIGN_IN_MESSAGE };
  const actionable = records
    .map(record => record.replace(/^\d{4}\/\d{2}\/\d{2}[ T]\d{2}:\d{2}:\d{2}\s*/, ""))
    .filter(record => !/^(?:NOTICE|INFO|DEBUG)\b/i.test(record) && !sharedClientNotice(record))
    .map(record => record.replace(/^(?:CRITICAL|ERROR):\s*/i, "").trim())
    .filter(Boolean);
  if (!actionable.length) return { silent: true, signIn: false, message: "" };
  return { silent: false, signIn: false, message: actionable[actionable.length - 1] };
}

export function authenticationFieldChanged(value: string, previous: string, secret: boolean): boolean {
  if (secret) return Boolean(value && value !== "••••••");
  const normalize = (input: string) => input.trim();
  const next = normalize(value);
  const old = normalize(previous);
  const isFalse = (input: string) => ["", "false"].includes(input.toLowerCase());
  return !(isFalse(next) && isFalse(old)) && next !== old;
}
