// Checks that the package workflow builds every installer that the website
// offers. It reads files only and needs no network.

import {readFileSync} from "node:fs";

const releaseFiles = JSON.parse(readFileSync("web/release-files.json", "utf8"));
const packageWorkflow = readFileSync(".github/workflows/package.yml", "utf8");
const packageMatrix = JSON.parse(readFileSync(".github/scripts/package-matrix.json", "utf8"));
const website = readFileSync("web/index.html", "utf8");
const artifacts = releaseFiles.artifacts || {};
const expectedFiles = Object.values(artifacts)
  .map((artifact) => String(artifact?.source || "").trim())
  .filter(Boolean);

if (!expectedFiles.length) {
  fail("web/release-files.json has no release artifacts.");
}

if (releaseFiles.retention !== 5) {
  fail("Release retention must be set to 5.");
}

const duplicates = expectedFiles.filter((fileName, index) => expectedFiles.indexOf(fileName) !== index);
if (duplicates.length) {
  fail(`web/release-files.json has duplicate download files: ${[...new Set(duplicates)].join(", ")}`);
}

for (const fileName of expectedFiles) {
  if (!packageMatrix.include.some(row => row.installer === fileName)) {
    fail(`Package workflow does not build release file: ${fileName}`);
  }
}
if (!packageWorkflow.includes('steps.policy.outputs.linux-matrix') || !packageWorkflow.includes('steps.policy.outputs.other-matrix')) {
  fail('Package workflow must use both classified package-matrix partitions.');
}

const selectorKeys = [...website.matchAll(/data-download-(?:standard|lean)="([^"]+)"/g)].map((match) => match[1]);
for (const key of selectorKeys) {
  if (!artifacts[key]) {
    fail(`Download selector references missing release key: ${key}`);
  }
}


for (const [key, artifact] of Object.entries(artifacts)) {
  for (const field of ["source", "platform", "architecture", "variant", "suffix"]) {
    if (!String(artifact?.[field] || "").trim()) {
      fail(`Release artifact ${key} is missing ${field}.`);
    }
  }
  if (releaseFiles.legacyDownloads?.[key] !== artifact.source) {
    fail(`Legacy download mapping for ${key} must match its artifact source.`);
  }
}

console.log(`Checked ${expectedFiles.length} release file name(s).`);

function fail(message) {
  console.error(message);
  process.exit(1);
}
