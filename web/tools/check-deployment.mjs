// Checks a running site: settings, storage, license keys and one download.
//
// Usage: node web/tools/check-deployment.mjs [address] [download key]. The site
// must be a real deployment or a local server.

import {readFileSync} from "node:fs";

const baseUrl = String(process.argv[2] || process.env.MOUNTLET_SITE_URL || "http://127.0.0.1:8788").replace(/\/+$/, "");
const releaseFiles = JSON.parse(readFileSync("web/release-files.json", "utf8"));
const downloadKey = process.argv[3] || process.env.MOUNTLET_DOWNLOAD_CHECK_KEY || "linux";

let health;
let download;
let publicKey;
let beta;
let releases;
try {
  health = await readJson(`${baseUrl}/api/health`);
  releases = await readJson(`${baseUrl}/api/releases`);
  publicKey = await readJson(`${baseUrl}/api/license/public-key`);
  const siteConfig = await fetch(`${baseUrl}/config.js`).then((response) => response.text());
  const betaKey = siteConfig.match(/publicBetaKey:\s*"([^"]+)"/)?.[1] || "";
  beta = betaKey
    ? await postJson(`${baseUrl}/api/license/validate`, {licenseKey: betaKey})
    : {ok: false, error: "Public beta key is missing from config.js."};
  download = await fetch(`${baseUrl}/api/download/${encodeURIComponent(downloadKey)}?version=${encodeURIComponent(releases.latest)}`, {redirect: "manual"});
} catch (error) {
  console.error(error.message || String(error));
  process.exit(1);
}

const result = {
  site: baseUrl,
  health,
  license: {
    publicKey: Boolean(publicKey.publicKey),
    publicBeta: beta,
  },
  download: {
    key: downloadKey,
    version: releases.latest,
    status: download.status,
    contentType: download.headers.get("content-type") || "",
  },
};

console.log(JSON.stringify(result, null, 2));

if (!health.ok || !health.functions) {
  fail("Pages Functions are not active.");
}
if (!health.dbBound) {
  fail("DB binding is missing.");
}
if (!health.downloadsBound) {
  fail("DOWNLOADS R2 binding is missing.");
}
if (!releases.latest || !releases.releases?.length || releases.releases.length > Number(releaseFiles.retention || 5)) {
  fail("The published release index is missing, empty, or exceeds its retention limit.");
}
if (!health.stripeConfigured) {
  fail("STRIPE_SECRET_KEY is missing.");
}
if (!publicKey.publicKey) {
  fail("The license public-key endpoint is unavailable.");
}
if (!beta.ok || beta.licenseKind !== "beta") {
  fail(`The public beta key is unavailable: ${beta.error || "unexpected response"}`);
}
if (download.status === 404) {
  fail(`Download object is missing from the bound R2 bucket: ${downloadKey}`);
}
if (download.status >= 400 || (download.headers.get("content-type") || "").includes("text/html")) {
  fail(`Download route is not returning an R2 object for ${downloadKey}.`);
}

async function readJson(url) {
  const response = await fetch(url, {headers: {accept: "application/json"}});
  const text = await response.text();
  try {
    return JSON.parse(text);
  } catch (_error) {
    throw new Error(`${url} did not return JSON. Status ${response.status}. Body: ${text.slice(0, 200)}`);
  }
}

async function postJson(url, body) {
  const response = await fetch(url, {
    method: "POST",
    headers: {"content-type": "application/json", accept: "application/json"},
    body: JSON.stringify(body),
  });
  const text = await response.text();
  try {
    return JSON.parse(text);
  } catch (_error) {
    throw new Error(`${url} did not return JSON. Status ${response.status}. Body: ${text.slice(0, 200)}`);
  }
}

function fail(message) {
  console.error(`\n${message}`);
  process.exit(1);
}
