// POST /api/report: receives reports from the app and the website's form.
//
// `support` goes to a private mailbox, or to the public repository if the
// sender agreed. `bug` and `crash` come from the app and need a GitHub issue;
// an e-mail alone does not count as delivered.

import {
  createReportIssue,
  githubConfig,
  githubConfigurationError,
  jsonResponse,
  normalizedReport,
  resendConfigured,
  sendReportEmail,
} from "../_lib/reports.js";

// Counts the bytes while reading, because the size header can be absent or wrong.
async function readReport(request) {
  const reader = request.body?.getReader();
  if (!reader) throw new Error("Missing body");
  const decoder = new TextDecoder();
  let length = 0;
  let text = "";
  try {
    for (;;) {
      const {done, value} = await reader.read();
      if (done) break;
      length += value.byteLength;
      if (length > 512 * 1024) {
        await reader.cancel();
        throw new Error("Report body too large");
      }
      text += decoder.decode(value, {stream: true});
    }
    const payload = JSON.parse(text + decoder.decode());
    if (!payload || typeof payload !== "object" || Array.isArray(payload)) throw new Error("Invalid body");
    return payload;
  } finally {
    reader.releaseLock();
  }
}

export async function onRequestPost({request, env}) {
  let payload;
  try {
    payload = await readReport(request);
  } catch (_error) {
    return jsonResponse({ok: false, error: "Invalid JSON."}, 400);
  }

  // A hidden field that people leave empty. A program that fills it gets the
  // usual reply, and the report is dropped.
  if (String(payload.website || "").trim()) {
    return jsonResponse({ok: true, id: ""});
  }

  const report = normalizedReport(payload);
  if (report.kind === "support" && report.message.trim().length < 10) {
    return jsonResponse({ok: false, error: "Please provide a little more detail."}, 400);
  }
  // Legacy desktop bug/crash reports have their own preview. The website
  // always uses support and must explicitly consent to a public bug report.
  if (report.kind === "support") {
    if (payload.publishPublicly === true) {
      if (report.metadata.category !== "problem" || !report.message.trim()) {
        return jsonResponse({ok: false, error: "Only bug reports can be published."}, 400);
      }
      const publicEnv = {
        REPORT_GITHUB_REPO: env.REPORT_PUBLIC_GITHUB_REPO,
        REPORT_GITHUB_TOKEN: env.REPORT_PUBLIC_GITHUB_TOKEN,
        REPORT_GITHUB_PROJECT_LABEL: env.REPORT_GITHUB_PROJECT_LABEL,
      };
      // The private repository must never be used as the public one.
      if (!githubConfig(publicEnv).enabled || githubConfig(publicEnv).repo.toLowerCase() === githubConfig(env).repo.toLowerCase()) {
        return jsonResponse({ok: false, error: "Public bug reporting is unavailable."}, 503);
      }
      try {
        const issue = await createReportIssue(publicEnv, {...report, kind: "bug", publicWebBug: true});
        return jsonResponse({ok: true, id: issue.id, issueUrl: issue.url});
      } catch {
        return jsonResponse({ok: false, error: "The public bug report could not be published."}, 502);
      }
    }
    if (!resendConfigured(env)) {
      return jsonResponse({ok: false, error: "Private support is temporarily unavailable."}, 503);
    }
    try {
      const receipt = await sendReportEmail(env, report);
      return jsonResponse({ok: true, id: receipt.id});
    } catch {
      return jsonResponse({ok: false, error: "The private request could not be sent."}, 502);
    }
  }

  const sinks = [];
  const failures = [];
  const githubState = githubConfig(env);
  const githubRequired = report.kind === "bug" || report.kind === "crash";

  if (githubState.enabled) {
    try {
      sinks.push(await createReportIssue(env, report));
    } catch (error) {
      failures.push(`GitHub: ${String(error.message || error).slice(0, 500)}`);
    }
  } else if (githubState.present || githubRequired) {
    failures.push(githubConfigurationError(githubState));
  }

  if (resendConfigured(env)) {
    try {
      sinks.push(await sendReportEmail(env, report));
    } catch (error) {
      failures.push(`Resend: ${String(error.message || error).slice(0, 500)}`);
    }
  }

  if (!githubState.present && !resendConfigured(env)) {
    return jsonResponse({ok: false, error: "Report delivery is not configured."}, 503);
  }
  const githubSink = sinks.find((sink) => sink.kind === "github");
  if (githubRequired && !githubSink) {
    return jsonResponse({
      ok: false,
      error: failures.find((failure) => failure.startsWith("GitHub:")) || "GitHub issue creation failed.",
      sinks,
    }, 502);
  }
  if (sinks.length === 0) {
    return jsonResponse({ok: false, error: failures.join("\n") || "Report delivery failed."}, 502);
  }
  return jsonResponse({
    ok: true,
    id: githubSink?.id || sinks[0]?.id || "",
    issueUrl: githubSink?.url || "",
    sinks,
    warning: failures.join("\n"),
  });
}
