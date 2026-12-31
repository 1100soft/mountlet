// Tests names, order and retirement of releases, and that the download page holds
// the parts that the choice of a download needs.

import {strict as assert} from "node:assert";
import {readFileSync} from "node:fs";
import {assertImmutableRelease} from "./immutable-release.mjs";
import {
  compareVersions,
  normalizeFileQualifier,
  normalizeVersion,
  readProjectVersion,
  releaseFileName,
  releaseObjectKey,
  removedObjectKeys,
  updatedReleaseIndex,
  validateReleaseRef,
} from "./release-layout.mjs";

const artifact = {platform: "windows", architecture: "x64", variant: "standard", suffix: "-setup.exe"};
assert.equal(readProjectVersion(), "0.7.8");
assert.equal(normalizeVersion("v0.6.3"), "0.6.3");
assert.equal(normalizeFileQualifier("preview-abcdef1"), "preview-abcdef1");
assert.throws(() => normalizeFileQualifier("preview/bad"), /Invalid release filename qualifier/);
assert.ok(compareVersions("0.7.0", "0.6.9") > 0);
assert.ok(compareVersions("0.7.0", "0.7.0-beta.2") > 0);
assert.doesNotThrow(() => validateReleaseRef("0.6.4", {GITHUB_REF_TYPE: "tag", GITHUB_REF_NAME: "v0.6.4"}));
assert.doesNotThrow(() => validateReleaseRef("0.7.7-preview.1", {GITHUB_REF_TYPE: "tag", GITHUB_REF_NAME: "v0.7.7-preview.1", MOUNTLET_BUILD_CHANNEL: "preview"}));
assert.throws(() => validateReleaseRef("0.7.5", {GITHUB_REF_TYPE: "tag", GITHUB_REF_NAME: "wip/preview-1", MOUNTLET_BUILD_CHANNEL: "production"}));
const immutable = {version:'0.7.7-preview.1',files:{linux:{objectKey:'v0.7.7-preview.1/linux.deb',sha256:'original'}}};
assert.doesNotThrow(() => assertImmutableRelease({releases:[immutable]},immutable));
assert.throws(() => assertImmutableRelease({releases:[immutable]}, {...immutable,files:{linux:{...immutable.files.linux,sha256:'different'}}}), /different contents/);
assert.throws(
  () => validateReleaseRef("0.6.4", {GITHUB_REF_TYPE: "tag", GITHUB_REF_NAME: "v0.6.3"}),
  /does not match project version/
);
assert.equal(releaseFileName("0.6.3", artifact), "mountlet-v0.6.3-windows-x64-standard-setup.exe");
assert.equal(releaseFileName("0.7.0", artifact, "preview-5d7b96c"), "mountlet-v0.7.0-preview-5d7b96c-windows-x64-standard-setup.exe");
assert.equal(
  releaseObjectKey("releases", "0.6.3", artifact),
  "releases/v0.6.3/windows/x64/standard/mountlet-v0.6.3-windows-x64-standard-setup.exe"
);
assert.equal(
  releaseObjectKey("releases", "0.7.0", artifact, "preview-5d7b96c"),
  "releases/v0.7.0/windows/x64/standard/mountlet-v0.7.0-preview-5d7b96c-windows-x64-standard-setup.exe"
);

const oldReleases = Array.from({length: 5}, (_, index) => ({
  version: `0.6.${index}`,
  publishedAt: `2026-07-0${index + 1}T00:00:00.000Z`,
  files: {windows: {objectKey: `releases/v0.6.${index}/windows.exe`}},
}));
const current = {
  version: "0.6.5",
  publishedAt: "2026-07-06T00:00:00.000Z",
  files: {windows: {objectKey: "releases/v0.6.5/windows.exe"}},
};
const index = updatedReleaseIndex({releases: oldReleases}, current, 5);
assert.equal(index.latest, "0.6.5");
assert.deepEqual(index.releases.map((release) => release.version), ["0.6.5", "0.6.4", "0.6.3", "0.6.2", "0.6.1"]);
assert.deepEqual(removedObjectKeys({releases: oldReleases}, index), ["releases/v0.6.0/windows.exe"]);

const rebuiltOld = updatedReleaseIndex(index, {
  version: "0.6.2",
  publishedAt: "2026-08-07T00:00:00.000Z",
  files: {windows: {objectKey: "releases/v0.6.2/rebuilt-windows.exe"}},
}, 5);
assert.equal(rebuiltOld.latest, "0.6.5");
const laterFinishedFirst = updatedReleaseIndex({releases:[{
  version:'0.7.6-preview.471',publishedAt:'2026-11-09T10:00:00Z',files:{},
}]}, {version:'0.7.6-preview.470',publishedAt:'2026-11-09T11:00:00Z',files:{}},5);
assert.equal(laterFinishedFirst.latest,'0.7.6-preview.471');
assert.deepEqual(laterFinishedFirst.releases.map(release=>release.version),['0.7.6-preview.471','0.7.6-preview.470'], 'Retain both releases even when builds finish in reverse order');
assert.deepEqual(rebuiltOld.releases.map((release) => release.version), ["0.6.5", "0.6.4", "0.6.3", "0.6.2", "0.6.1"]);

const downloadPage = readFileSync(new URL("../index.html", import.meta.url), "utf8");
const websiteScript = readFileSync(new URL("../script.js", import.meta.url), "utf8");
assert.match(downloadPage, /id="apt-install"[^>]*hidden/);
assert.match(downloadPage, /id="apt-setup-command"/);
assert.match(downloadPage, /id="apt-version-install-command"/);
assert.match(downloadPage, /sudo apt install mountlet-preview/);
assert.match(websiteScript, /input\?\.value === "linux-x64"/);
assert.match(websiteScript, /lean \? "mountlet-lean" : "mountlet"/);
assert.match(websiteScript, /lean \? "mountlet-lean-preview" : "mountlet-preview"/);
assert.match(websiteScript, /selectedOption\?\.dataset\.latest === "true"/);
assert.match(
  websiteScript,
  /!version \|\| selectedOption\?\.dataset\.latest === "true"\s*\n\s*\? `sudo apt install \$\{packageName\}`\s*\n\s*: `sudo apt install \$\{packageName\}=\$\{version\}`/
);
assert.ok(downloadPage.indexOf('id="release-version"') < downloadPage.indexOf('id="apt-install"'));
assert.ok(downloadPage.indexOf('id="apt-install"') < downloadPage.indexOf('id="selected-download-button"'));
assert.ok(downloadPage.indexOf('id="selected-download-button"') < downloadPage.indexOf('id="download-platform-label"'));
assert.match(downloadPage, /id="public-beta-key-output"/);
assert.match(websiteScript, /setPurchaseFollowupVisible\(false\);\s*setAddDeviceEnabled\(false\);/);

console.log("Release layout checks passed.");
