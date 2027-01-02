#!/usr/bin/env node
// Tests the Stripe webhook and the activation against a real SQLite database with
// the tables of the website. Needs no network and no settings.

import assert from "node:assert/strict";
import {createHmac, generateKeyPairSync} from "node:crypto";
import {readFileSync} from "node:fs";
import {DatabaseSync} from "node:sqlite";

import {onRequestPost as activate} from "../../functions/api/license/activate.js";
import {onRequestPost as webhook} from "../../functions/api/license/stripe-webhook.js";

const SECRET = "fixture-webhook-secret";
const schema = readFileSync(new URL("../schema.sql", import.meta.url), "utf8");
const keys = generateKeyPairSync("ec", {namedCurve: "P-256"});

// The part of Cloudflare's D1 that these endpoints use. `failOn` makes the next
// statement that contains it fail once, as after a lost connection.
function newDatabase() {
  const sqlite = new DatabaseSync(":memory:");
  sqlite.exec("PRAGMA foreign_keys = ON");
  sqlite.exec(schema);
  const database = {failOn: "", sqlite};
  const statement = (sql, values = []) => {
    const execute = (method) => {
      if (database.failOn && sql.includes(database.failOn)) {
        database.failOn = "";
        throw new Error("Fixture: connection lost");
      }
      return sqlite.prepare(sql)[method](...values);
    };
    return {
      bind: (...bound) => statement(sql, bound),
      first: async () => execute("get") ?? null,
      all: async () => ({results: execute("all")}),
      run: async () => execute("run"),
      execute,
    };
  };
  database.prepare = (sql) => statement(sql);
  database.batch = async (statements) => {
    sqlite.exec("BEGIN");
    try {
      const results = statements.map((item) => item.execute("run"));
      sqlite.exec("COMMIT");
      return results;
    } catch (error) {
      sqlite.exec("ROLLBACK");
      throw error;
    }
  };
  return database;
}

const newEnv = () => ({
  DB: newDatabase(),
  STRIPE_WEBHOOK_SECRET: SECRET,
  LICENSE_SIGNING_PRIVATE_KEY: keys.privateKey.export({type: "pkcs8", format: "pem"}),
});

async function checkout(env, session) {
  const body = JSON.stringify({type: "checkout.session.completed", data: {object: session}});
  const time = Math.floor(Date.now() / 1000);
  const signature = createHmac("sha256", SECRET).update(`${time}.${body}`).digest("hex");
  const request = new Request("https://fixture.invalid/webhook", {
    method: "POST", body, headers: {"stripe-signature": `t=${time},v1=${signature}`},
  });
  const response = await webhook({request, env});
  return {status: response.status, reply: await response.json()};
}

const rows = (env, sql) => env.DB.sqlite.prepare(sql).all();
const purchase = {id: "cs_1", metadata: {device_count: "2"}};

// A purchase that cannot be stored completely is not stored at all, so Stripe's
// next attempt creates one license.
{
  const env = newEnv();
  env.DB.failOn = "INSERT INTO payments";
  assert.equal((await checkout(env, purchase)).status, 500);
  assert.equal(rows(env, "SELECT id FROM licenses").length, 0);
  assert.equal((await checkout(env, purchase)).status, 200);
  assert.equal((await checkout(env, purchase)).reply.duplicate, true);
  assert.equal(rows(env, "SELECT id FROM licenses").length, 1);

  const [{id, license_id: licenseId}] = rows(env, "SELECT * FROM payments");
  assert(id);
  const more = {id: "cs_2", metadata: {kind: "add_devices", license_id: licenseId, device_count: "3"}};
  env.DB.failOn = "INSERT INTO payments";
  assert.equal((await checkout(env, more)).status, 500);
  assert.equal((await checkout(env, more)).status, 200);
  assert.equal((await checkout(env, more)).reply.duplicate, true);
  assert.equal(rows(env, "SELECT max_devices FROM licenses")[0].max_devices, 5);
}

// The same event twice at the same time.
{
  const env = newEnv();
  const replies = await Promise.all([checkout(env, purchase), checkout(env, purchase)]);
  assert(replies.some(({status}) => status === 200));
  assert.equal(rows(env, "SELECT id FROM licenses").length, 1);
}

// A Mac gets a fingerprint with its hardware ID, and stays the same device.
{
  const env = newEnv();
  await checkout(env, purchase);
  const [{license_key: licenseKey}] = rows(env, "SELECT license_key FROM payments");
  const start = async (deviceFingerprint, previousFingerprint) => {
    const request = new Request("https://fixture.invalid/", {
      method: "POST",
      body: JSON.stringify({licenseKey, deviceFingerprint, previousFingerprint}),
    });
    const response = await activate({request, env});
    const {token} = await response.json();
    return {status: response.status, device: token && JSON.parse(Buffer.from(token.split(".")[1], "base64url")).deviceId};
  };
  const old = await start("old");
  const first = await start("first", "old");
  assert.equal(first.device, old.device);
  assert.equal((await start("first", "old")).device, old.device);
  // Another Mac that had the same old fingerprint is a device of its own.
  const second = await start("second", "old");
  assert.equal(second.status, 200);
  assert.notEqual(second.device, old.device);
  assert.equal(rows(env, "SELECT id FROM devices").length, 2);
  assert.equal((await start("third", "old")).status, 409);
}

console.log("License tests passed.");
