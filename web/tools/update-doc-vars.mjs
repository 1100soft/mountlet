// Writes the addresses and variable names of functions/_lib/public-vars.js into
// the marked block of web/README.md. Do not edit that block by hand.

import {readFileSync, writeFileSync} from "node:fs";
import {resolve} from "node:path";
import {fileURLToPath} from "node:url";
import {PUBLIC_VARS} from "../../functions/_lib/public-vars.js";

const root = resolve(fileURLToPath(new URL("../..", import.meta.url)));
const vars = PUBLIC_VARS;

const generated = [
  `- Production website: ${vars.productionSiteUrl}`,
  `- Production license API: ${vars.productionSiteUrl}${vars.licenseApiPath}`,
  `- Production report API: ${vars.productionSiteUrl}${vars.reportApiPath}`,
  `- Relocated app API override: \`${vars.env.licenseApiUrl}\``,
  `- Relocated purchase-site override: \`${vars.env.licenseSiteUrl}\``,
  `- Relocated report API override: \`${vars.env.reportApiUrl}\``,
  `- Resend API key: \`${vars.env.resendApiKey}\``,
  `- Resend sender: \`${vars.env.resendFrom}\``,
  `- Optional Resend reply-to: \`${vars.env.resendReplyTo}\``,
  `- Resend sender alias: \`${vars.env.emailFrom}\``,
  `- Optional Resend reply-to alias: \`${vars.env.emailReplyTo}\``,
  `- Optional report sender: \`${vars.env.reportFrom}\``,
  `- Optional report recipient: \`${vars.env.reportTo}\``,
  `- GitHub report token: \`${vars.env.reportGithubToken}\``,
  `- GitHub report repository: \`${vars.env.reportGithubRepo}\``,
  `- GitHub report project label: \`${vars.env.reportGithubProjectLabel}\` (\`Mountlet\`)`,
  `- Optional GitHub report labels: \`${vars.env.reportGithubLabels}\``,
  `- Stripe secret key: \`${vars.env.stripeSecretKey}\``,
  `- Stripe webhook secret: \`${vars.env.stripeWebhookSecret}\``,
].join("\n");

const path = resolve(root, "web/README.md");
const original = readFileSync(path, "utf8");
const next = replaceGeneratedBlock(original, generated);
if (next !== original) {
  writeFileSync(path, next, "utf8");
}

function replaceGeneratedBlock(text, content) {
  const start = "<!-- mountlet-vars:start -->";
  const end = "<!-- mountlet-vars:end -->";
  const pattern = new RegExp(`${escapeRegExp(start)}[\\s\\S]*?${escapeRegExp(end)}`);
  const block = `${start}\n${content}\n${end}`;
  if (!pattern.test(text)) {
    throw new Error(`Missing generated docs markers: ${start} ... ${end}`);
  }
  return text.replace(pattern, block);
}

function escapeRegExp(value) {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}
