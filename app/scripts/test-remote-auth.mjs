import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import ts from "typescript";

// Exercise the same TypeScript helpers used by both remote dialogs.
const source = await readFile(new URL("../src/remote_auth.ts", import.meta.url), "utf8");
const { outputText } = ts.transpileModule(source, {
  compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 },
});
const { authenticationFieldChanged, defaultOAuthClient, describeRemoteFailure, updateOAuthClientOptions, googleAccountValue, OAUTH_REMOTE_TYPES } = await import(
  `data:text/javascript;base64,${Buffer.from(outputText).toString("base64")}`
);

assert.deepEqual([...OAUTH_REMOTE_TYPES].sort(), ["box", "drive", "dropbox", "gphotos", "onedrive", "pcloud"]);
for (const provider of OAUTH_REMOTE_TYPES) {
  assert.equal(defaultOAuthClient(provider, {}), "rclone");
  assert.equal(defaultOAuthClient(provider, { [provider]: true }), "mountlet");
  const select = { options: [{ value: "mountlet" }, { value: "rclone" }, { value: "custom" }, { value: "reuse:drive-source" }] };
  updateOAuthClientOptions(select, provider, {});
  assert.equal(select.options[0].disabled, true);
  assert.equal(select.options[1].disabled, false);
  assert.equal(select.options[3].disabled, provider !== "drive" && provider !== "gphotos");
  updateOAuthClientOptions(select, provider, { [provider]: true });
  assert.equal(select.options[0].disabled, false);
}
assert.equal(googleAccountValue(" user "), "user@gmail.com");
assert.equal(googleAccountValue(" user@example.com "), "user@example.com");
assert.equal(googleAccountValue(" "), "");
// The shape that `frontend_receives_the_kind_and_the_wording_only` in rclone_messages.rs pins down.
assert.deepEqual(describeRemoteFailure({ kind: "signInRequired", message: "This remote needs to be signed in." }), { silent: false, signIn: true, message: "This remote needs to be signed in." });
// The wording decides nothing.
assert.deepEqual(describeRemoteFailure({ kind: null, message: "permission denied: unauthorized" }), { silent: false, signIn: false, message: "permission denied: unauthorized" });
// Everything below goes with the temporary text classifier in remote_auth.ts.
const photosLog = `2026/11/25 12:44:54 NOTICE: R Package__Google Photos: This remote uses rclone's shared Google Photos client_id, which is being retired and will stop working during 2026. Create your own client_id to avoid interruption: https://rclone.org/googlephotos/#making-your-own-client-id 2026/11/25 12:44:54 CRITICAL: Failed to create file system for "R Package__Google Photos:": failed to configure google photos: empty token found - please run "rclone config reconnect R Package__Google Photos:"`;
assert.deepEqual(describeRemoteFailure(photosLog), { silent: false, signIn: true, message: "This remote needs to be signed in." });
assert.deepEqual(describeRemoteFailure("2026/11/25 12:44:54 NOTICE: Example: This remote uses rclone's shared Google Photos client_id, which is being retired and will stop working during 2026."), { silent: true, signIn: false, message: "" });
assert.deepEqual(describeRemoteFailure("This remote needs to be signed in."), { silent: false, signIn: true, message: "This remote needs to be signed in." });
assert.deepEqual(describeRemoteFailure("The passwords did not match."), { silent: false, signIn: false, message: "The passwords did not match." });
const reconnectUsage = `Error: config failed to refresh token: failed to start auth webserver: listen tcp 127.0.0.1:53682: bind: address already in use\nUsage:\n  rclone config reconnect remote: [flags]\nUse "rclone help backends" for a list of supported services.\n2026/11/26 16:59:50 NOTICE: Fatal error: config failed to refresh token: failed to start auth webserver: listen tcp 127.0.0.1:53682: bind: address already in use`;
assert.deepEqual(describeRemoteFailure(reconnectUsage), { silent: false, signIn: false, message: "Sign-in is already open in the browser. Finish that, then try again." });
assert.deepEqual(describeRemoteFailure('Use "rclone help backends" for a list of supported services.'), { silent: true, signIn: false, message: "" });
assert.deepEqual(describeRemoteFailure("daemon exited with error code 1"), { silent: false, signIn: false, message: "The mount process quit before the drive was available." });
assert.deepEqual(describeRemoteFailure('CRITICAL: Fatal error: failed to mount FUSE fs: "/tmp/point" is not empty\nCRITICAL: Fatal error: daemon exited with error code 1'), { silent: false, signIn: false, message: 'failed to mount FUSE fs: "/tmp/point" is not empty' });

for (const [next, previous, secret, expected] of [
  ["••••••", "stored-secret", true, false],
  ["", "stored-secret", true, false],
  ["new-secret", "stored-secret", true, true],
  ["new-client", "old-client", false, true],
  [" client ", "client", false, false],
  ["", "FALSE", false, false],
  ["false", "", false, false],
  ["true", "false", false, true],
  ["", "client", false, true],
]) {
  assert.equal(authenticationFieldChanged(next, previous, secret), expected);
}

console.log("Remote authentication checks passed.");

for (const message of ["invalid iCloud trust token", "expired access token", "interaction_required", "Invalid Credentials"]) {
  assert.equal(describeRemoteFailure(message).signIn, true, message);
}
assert.equal(describeRemoteFailure("permission denied: read-only album").signIn, false);
assert.equal(describeRemoteFailure(String.raw`ERROR : error listing: HTTP error 421 (421 Misdirected Request) returned body: "{\"reason\":\"Invalid global session\",\"error\":2}"`).signIn, true);
assert.equal(describeRemoteFailure("ERROR : HTTP error 421 (421 Misdirected Request)").signIn, false);

assert.equal(describeRemoteFailure('requestPCS(iclouddrive): HTTP error 421 returned body: {"error":"Missing X-APPLE-WEBAUTH-TOKEN cookie"}').signIn, true);
const incorrectCode = describeRemoteFailure('validate2FACode failed: HTTP error 400 returned body: {\n"title":"Incorrect Verification Code"\n}');
assert.deepEqual(incorrectCode, { silent: false, signIn: false, message: "That verification code was incorrect. Try signing in again with a new code." });
assert.equal(describeRemoteFailure('HTTP error 500 returned body: {"internal":"details"}').message, "The cloud service couldn't complete the request. Try again.");
