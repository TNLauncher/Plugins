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

test("wardrobe uses the launcher session and rejects invalid slots and foreign textures", async () => {
  const outfit = { name: "Flight", skin: null, slim: false, elytra: skin.url, cape: null };
  const saved = { slot: 10, ...outfit };
  const { provider, calls } = setup([200, { outfits: [saved] }], [204], [204], [200, { outfits: [{ ...saved, cape: "https://example.org" }] }]);
  assert.deepEqual(await provider.wardrobe(account), [saved]);
  await provider.setOutfit(account, 0, outfit);
  await provider.setOutfit(account, 10, null);
  await assert.rejects(provider.setOutfit(account, 0, null), /slot/);
  await assert.rejects(provider.setOutfit(account, 11, outfit), /slot/);
  await assert.rejects(provider.wardrobe(account), /Invalid response/);
  assert.deepEqual(calls.map(c => c.method), ["GET", "PUT", "DELETE", "GET"]);
  assert.equal(calls[1].url, base + "/v1/wardrobe/0");
  assert.deepEqual(calls[1].body, outfit);
  for (const call of calls) assert.equal(call.headers.Authorization, "Bearer " + sessionToken);
});

test("accessories round trip in one outfit, including explicit removal and retired IDs", async () => {
  const outfit = { name: "Shoes", skin: null, slim: false, elytra: null, cape: null };
  const accessories = { head: { id: "retired" }, pets: { id: "rune-water" }, feet: { id: "sneakers", color: "#3688Ff" } };
  const row = { slot: 0, ...outfit, accessories };
  const { provider, calls } = setup([200, { outfits: [] }], [204], [200, { outfits: [row] }], [204], [204], [409]);
  assert.equal(manifest.contributes.account.accessories, true);
  assert.deepEqual(await provider.wardrobe({ ...account, pets: true }), []);
  await provider.setOutfit({ ...account, pets: true }, 0, { ...outfit, accessories });
  assert.deepEqual(await provider.wardrobe({ ...account, pets: true }), [row]);
  await provider.setOutfit({ ...account, pets: true }, 10, { ...outfit, accessories: {} });
  await provider.setOutfit({ ...account, pets: true }, 10, outfit);
  assert.deepEqual(calls.map(c => c.body), [undefined, { ...outfit, accessories }, undefined, { ...outfit, accessories: {} }, outfit]);
  await assert.rejects(provider.setOutfit({ ...account, pets: true }, 0, { ...outfit, accessories }), /Outfit changed/);
  assert.ok(calls.every(c => c.url.endsWith("?pets=1")));
  assert.ok(calls.every(c => c.headers.Authorization === "Bearer " + sessionToken));
});

test("rejects malformed accessories in either direction", async () => {
  for (const accessories of [null, [], { ear: { id: "hat" } }, { back: { id: "bag" }, wings: { id: "pair" } },
    ...[null, {}, { id: "../x" }, { id: "x".repeat(65) }, { id: "hat", color: null }, { id: "hat", color: "#000" },
      { id: "hat", url: "https://example.org" }].map(head => ({ head }))]) {
    const outfit = { name: "Hat", skin: null, slim: false, elytra: null, cape: null, accessories };
    const { provider, calls } = setup([200, { outfits: [{ slot: 1, ...outfit }] }]);
    await assert.rejects(provider.setOutfit(account, 1, outfit), /Invalid response/);
    await assert.rejects(provider.wardrobe(account), /Invalid response/);
    assert.deepEqual(calls.map(c => c.method), ["GET"]);
  }
});
