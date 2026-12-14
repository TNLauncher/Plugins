import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { activate } from "./main.js";

const manifest = JSON.parse(readFileSync(new URL("./manifest.json", import.meta.url)));
const base = "https://api.tnlauncher.fun";
const uuid = "1234567812344234a234123456789abc";
const sessionToken = "s".repeat(43);
const accessToken = "g".repeat(43);
const profile = { name: "PlayerOne", uuid, sessionToken };
const fields = { username: "PlayerOne", password: "example password" };
const account = { name: profile.name, uuid, data: { sessionToken } };
const skin = { url: base + "/textures/" + "a".repeat(64), slim: true };

function setup(...responses) {
  let provider;
  const calls = [];
  activate({
    accounts: { register(p) { provider = p; } },
    net: { async fetch(url, { method, headers, body }) {
      calls.push({ url, method, headers, body: body && JSON.parse(body) });
      const [status, value] = responses.shift();
      return { status, ok: status >= 200 && status < 300, json() { return JSON.parse(JSON.stringify(value)); } };
    } },
  });
  return { provider, calls };
}

test("only explicit registration creates a player, password never persisted", async () => {
  const { provider, calls } = setup([201, profile], [200, profile]);
  assert.equal(manifest.contributes.account.registration, true);
  assert.deepEqual(await provider.login({ ...fields, extra: "unused" }, true), account);
  assert.deepEqual(await provider.login(fields), account);
  assert.deepEqual(calls, ["accounts", "sessions"].map(path => ({
    url: base + "/v1/" + path, method: "POST", body: fields, headers: { "Content-Type": "application/json" },
  })));
});

test("rejects invalid input, conflicting names and invalid responses without echoing secrets", async () => {
  const { provider, calls } = setup([409], [401, fields], [200, { ...profile, uuid: "bad" }], [200], [200, { ...profile, name: "Another" }]);
  await assert.rejects(provider.login({ ...fields, username: "../" }), /3–16/);
  await assert.rejects(provider.login({ ...fields, password: "short" }, true), /12 characters/);
  assert.equal(calls.length, 0);
  await assert.rejects(provider.login(fields, true), /taken/);
  await assert.rejects(provider.login(fields), { message: "Check your player name and password" });
  for (let i = 0; i < 3; i++) await assert.rejects(provider.login(fields), /Invalid response/);
});

test("launch uses a separate game token, the pinned agent and the TN profile", async () => {
  const { provider, calls } = setup([200, { uuid, accessToken }], [401], [200, { uuid, accessToken: sessionToken }], [200, { uuid: "other", accessToken }]);
  const result = await provider.session(account);
  assert.deepEqual(calls[0], { url: base + "/v1/game-sessions", method: "POST", headers: { Authorization: "Bearer " + sessionToken }, body: undefined });
  assert.equal(result.token, accessToken);
  assert.equal(result.uuid, uuid);
  assert.deepEqual(result.data, account.data);
  assert.equal(result.userType, "mojang");
  assert.equal(result.javaAgent.options, base + "/yggdrasil/");
  assert.deepEqual(manifest.permissions.downloads, [result.javaAgent.url]);
  assert.equal(result.javaAgent.sha256, "9c7f4343e6c82034958ffb48c14a2cb0c85928be7283103ce17da00c6d5a7b10");
  await assert.rejects(provider.session(account), /expired/);
  await assert.rejects(provider.session(account), /Invalid response/);
  await assert.rejects(provider.session(account), /Invalid response/);
});

test("skin lookup is public and limited to immutable TN texture URLs", async () => {
  const { provider, calls } = setup([200, skin], [204], [200, { ...skin, url: skin.url.replace(".fun", ".fun.invalid") }]);
  assert.deepEqual(await provider.skin(account), skin);
  assert.equal(await provider.skin(account), null);
  await assert.rejects(provider.skin(account), /Invalid response/);
  assert.deepEqual(calls[0], { url: base + "/v1/players/" + uuid + "/skin", method: "GET", headers: {}, body: undefined });
});

test("skin upload and reset require the saved launcher session", async () => {
  const { provider, calls } = setup([204], [204], [401]);
  const upload = { png: "base64", slim: true };
  assert.equal(manifest.contributes.account.skinUpload, true);
  await assert.rejects(provider.setSkin({ ...account, data: null }, upload), /expired/);
  await provider.setSkin(account, upload);
  await provider.setSkin(account, null);
  await assert.rejects(provider.setSkin(account, upload), /expired/);
  assert.deepEqual(calls.map(c => c.method), ["PUT", "DELETE", "PUT"]);
  assert.deepEqual(calls[0].body, upload);
  assert.equal(calls[1].body, undefined);
  for (const call of calls) {
    assert.equal(call.url, base + "/v1/skin");
    assert.equal(call.headers.Authorization, "Bearer " + sessionToken);
  }
});
