// What the pages need to know about signing in: which remotes can, with which OAuth client,
// and what to show when a command fails.

/** Providers that use rclone's browser-based OAuth configuration flow. */
export const OAUTH_REMOTE_TYPES = new Set(["drive", "gphotos", "dropbox", "onedrive", "box", "pcloud"]);

/** Whether Mountlet can sign in to it again. Others need new values in their settings. */
export function canSignIn(provider: string): boolean {
  return OAUTH_REMOTE_TYPES.has(provider) || provider === "iclouddrive";
}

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

/**
 * Why a command failed, as `rclone_messages.rs` reports it. `message` is ready to
 * show. React to `kind`, never to the wording. It is null for Mountlet's own
 * messages.
 */
export interface Failure {
  kind: string | null;
  message: string;
}

export const SIGN_IN_REQUIRED = "signInRequired";
const SIGN_IN_CANCELED = "signInCanceled";

function isFailure(error: unknown): error is Failure {
  return typeof error === "object" && error !== null && "kind" in error && "message" in error;
}

export function isCanceledSignIn(error: unknown): boolean {
  return isFailure(error) && error.kind === SIGN_IN_CANCELED;
}

/** What to show for an error, and whether signing in would solve it. */
export function describeRemoteFailure(error: unknown): { silent: boolean; signIn: boolean; message: string } {
  if (isFailure(error)) return { silent: isCanceledSignIn(error), signIn: error.kind === SIGN_IN_REQUIRED, message: error.message };
  // Mountlet wrote this text itself.
  const message = (error instanceof Error ? error.message : String(error ?? "")).trim();
  return { silent: !message, signIn: false, message };
}

/** Password controls use a placeholder for an unchanged stored value. */
export function authenticationFieldChanged(value: string, previous: string, secret: boolean): boolean {
  if (secret) return Boolean(value && value !== "••••••");
  const next = value.trim();
  const old = previous.trim();
  const isFalse = (input: string) => ["", "false"].includes(input.toLowerCase());
  return !(isFalse(next) && isFalse(old)) && next !== old;
}
