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
assert.deepEqual(describeRemoteFailure("The passwords do not match: token expired."), { silent: false, signIn: false, message: "The passwords do not match: token expired." });
assert.deepEqual(describeRemoteFailure(new Error("Enter a custom client ID.")), { silent: false, signIn: false, message: "Enter a custom client ID." });
for (const nothing of ["", " ", null, undefined]) assert.equal(describeRemoteFailure(nothing).silent, true);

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
