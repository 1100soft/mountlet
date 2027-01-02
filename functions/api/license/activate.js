// POST /api/license/activate: gives this device a slot of the license and
// returns a signed token.
//
// A device is recognized by the hash of its fingerprint. An active device
// keeps its slot, and a deactivated one needs a free slot again.
//
// Up to version 0.7.8, the fingerprint of a Mac did not contain its hardware ID.
// `previousFingerprint` is that old one. A device that has it gets the new one, so
// that it stays the same device. Another Mac with the same old one is then new.

import {
  activeDeviceCount,
  deviceHash,
  handleError,
  jsonResponse,
  loadActiveLicenseByKey,
  nowIso,
  randomId,
  readJson,
  signLicenseToken,
  tokenPayload
} from "../../_lib/license.js";
import {assertLicenseUsable, refreshSubscriptionLicense} from "../../_lib/stripe-subscriptions.js";

export async function onRequestPost({request, env}) {
  try {
    const body = await readJson(request);
    let license = await loadActiveLicenseByKey(env, body.licenseKey);
    license = await refreshSubscriptionLicense(env, license);
    assertLicenseUsable(license);
    const hash = await deviceHash(body.deviceFingerprint);
    const now = nowIso();
    const findDevice = (wanted) => env.DB.prepare(
      "SELECT * FROM devices WHERE license_id = ? AND device_hash = ?"
    ).bind(license.id, wanted).first();
    let device = await findDevice(hash);
    if (!device && body.previousFingerprint) {
      device = await findDevice(await deviceHash(body.previousFingerprint));
      if (device) {
        await env.DB.prepare("UPDATE devices SET device_hash = ? WHERE id = ?").bind(hash, device.id).run();
      }
    }
    if (device && !device.deactivated_at) {
      await env.DB.prepare(
        "UPDATE devices SET device_label = ?, platform = ?, app_version = ?, last_seen_at = ? WHERE id = ?"
      ).bind(
        String(body.deviceLabel || device.device_label || "This device"),
        String(body.platform || ""),
        String(body.appVersion || ""),
        now,
        device.id
      ).run();
      device = await env.DB.prepare("SELECT * FROM devices WHERE id = ?").bind(device.id).first();
    } else {
      const activeCount = await activeDeviceCount(env, license.id);
      if (activeCount >= Number(license.max_devices || 0)) {
        return jsonResponse({error: "This license has no remaining device slots."}, 409);
      }
      if (device) {
        await env.DB.prepare(
          "UPDATE devices SET device_label = ?, platform = ?, app_version = ?, activated_at = ?, last_seen_at = ?, deactivated_at = NULL WHERE id = ?"
        ).bind(
          String(body.deviceLabel || device.device_label || "This device"),
          String(body.platform || ""),
          String(body.appVersion || ""),
          now,
          now,
          device.id
        ).run();
        device = await env.DB.prepare("SELECT * FROM devices WHERE id = ?").bind(device.id).first();
      } else {
        const id = randomId("dev");
        await env.DB.prepare(
          "INSERT INTO devices (id, license_id, device_hash, device_label, platform, app_version, activated_at, last_seen_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)"
        ).bind(
          id,
          license.id,
          hash,
          String(body.deviceLabel || "This device"),
          String(body.platform || ""),
          String(body.appVersion || ""),
          now,
          now
        ).run();
        device = await env.DB.prepare("SELECT * FROM devices WHERE id = ?").bind(id).first();
      }
    }
    const token = await signLicenseToken(env, tokenPayload(license, device));
    return jsonResponse({token});
  } catch (error) {
    return handleError(error);
  }
}
