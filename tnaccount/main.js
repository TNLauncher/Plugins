// @ts-check
/** @typedef {import("../packages/plugin-api").TN} TN */

const API = "https://api.tnlauncher.fun";
const AGENT = {
  url: "https://authlib-injector.yushi.moe/artifact/56/authlib-injector-1.2.8.jar",
  filename: "authlib-injector-1.2.8.jar",
  sha256: "9c7f4343e6c82034958ffb48c14a2cb0c85928be7283103ce17da00c6d5a7b10",
  options: API + "/yggdrasil/",
};
const NAME = /^[A-Za-z0-9_]{3,16}$/;
const TEXTURE = /^https:\/\/api\.tnlauncher\.fun\/textures\/[a-f0-9]{64}$/;
const INVALID = "Invalid response from TNLauncher";
const EXPIRED = "TNLauncher session expired. Sign in again.";

/** @param {unknown} value */
function token(value, message = INVALID) {
  if (typeof value !== "string" || !/^[A-Za-z0-9_.-]{32,2048}$/.test(value)) throw new Error(message);
  return value;
}

/** @param {unknown} data */
function sessionToken(data) {
  return token(/** @type {{sessionToken?: string} | null} */ (data)?.sessionToken, EXPIRED);
}

const SLOTS = new Set(["head", "face", "neck", "chest", "back", "wings", "hands", "waist", "legs", "feet", "tail", "shoulders", "pets"]);

/** @param {unknown} items */
function checkAccessories(items) {
  if (items === undefined) return;
  if (!items || typeof items !== "object" || Array.isArray(items) || ("back" in items && "wings" in items)) throw new Error(INVALID);
  for (const [slot, item] of Object.entries(items)) {
    if (!SLOTS.has(slot) || !item || typeof item.id !== "string" || !/^[a-z0-9][a-z0-9-]{0,63}$/.test(item.id) ||
        Object.keys(item).some(k => k !== "id" && k !== "color") ||
        (item.color !== undefined && (typeof item.color !== "string" || !/^#[0-9a-f]{6}$/i.test(item.color)))) throw new Error(INVALID);
  }
}

/** @param {TN} tn */
export function activate(tn) {
  /** @param {string} method @param {string} path @param {object} [body] @param {string} [bearer] */
  async function request(method, path, body, bearer) {
    /** @type {Record<string, string>} */
    const headers = {};
    if (bearer) headers.Authorization = "Bearer " + bearer;
    if (body) headers["Content-Type"] = "application/json";
    const res = await tn.net.fetch(API + "/v1/" + path, { method, headers, body: JSON.stringify(body) });
    if (res.status === 401 || res.status === 403) throw new Error(bearer ? EXPIRED : "Check your player name and password");
    if (res.status === 409) throw new Error(path.startsWith("wardrobe/") ? "Outfit changed. Reload the wardrobe and try again." : "That player name is taken");
    if (res.status === 429) throw new Error("Too many requests. Try again later.");
    if (!res.ok) throw new Error("TNLauncher returned HTTP " + res.status);
    if (res.status === 204) return null;
    // Never pass a response body or a JSON parser's excerpt to the UI.
    let result;
    try {
      result = res.json();
    } catch {
      throw new Error(INVALID);
    }
    if (!result || typeof result !== "object") throw new Error(INVALID);
    return /** @type {Record<string, unknown>} */ (result);
  }

  tn.accounts.register({
    async login({ username, password }, create = false) {
      username = username?.trim();
      if (!NAME.test(username || "")) throw new Error("Use 3–16 letters, numbers or underscores");
      if (!password) throw new Error("Enter your password");
      if (create && [...password].length < 12) throw new Error("Use at least 12 characters for your password");
      const r = await request("POST", create ? "accounts" : "sessions", { username, password });
      if (typeof r?.name !== "string" || !NAME.test(r.name) || r.name.toLowerCase() !== username.toLowerCase() ||
          typeof r.uuid !== "string" || !/^[0-9a-f]{32}$/.test(r.uuid)) throw new Error(INVALID);
      return { name: r.name, uuid: r.uuid, data: { sessionToken: token(r.sessionToken) } };
    },

    async session({ name, uuid, data }) {
      const bearer = sessionToken(data);
      const r = await request("POST", "game-sessions", undefined, bearer);
      if (r?.uuid !== uuid || r.accessToken === bearer) throw new Error(INVALID);
      return { name, uuid, data, token: token(r.accessToken), userType: "mojang", javaAgent: AGENT };
    },

    async skin({ uuid }) {
      const r = await request("GET", "players/" + encodeURIComponent(uuid) + "/skin");
      if (!r) return null;
      if (typeof r.url !== "string" || !TEXTURE.test(r.url) ||
          typeof r.slim !== "boolean") throw new Error(INVALID);
      return { url: r.url, slim: r.slim };
    },

    async wardrobe({ data, pets }) {
      const r = await request("GET", pets ? "wardrobe?pets=1" : "wardrobe", undefined, sessionToken(data));
      if (!Array.isArray(r?.outfits) || r.outfits.length > 11) throw new Error(INVALID);
      const slots = new Set();
      for (const o of r.outfits) {
        if (!o || !Number.isInteger(o.slot) || o.slot < 0 || o.slot > 10 || slots.has(o.slot) ||
            typeof o.name !== "string" || o.name.length > 32 || typeof o.slim !== "boolean" ||
            ![o.skin, o.cape, o.elytra].every(t => t === null || (typeof t === "string" && TEXTURE.test(t)))) throw new Error(INVALID);
        checkAccessories(o.accessories);
        slots.add(o.slot);
      }
      return r.outfits;
    },

    async setOutfit({ data, pets }, slot, outfit) {
      if (!Number.isInteger(slot) || slot < (outfit ? 0 : 1) || slot > 10) throw new Error("Invalid wardrobe slot");
      checkAccessories(outfit?.accessories);
      const result = await request(outfit ? "PUT" : "DELETE", "wardrobe/" + slot + (pets ? "?pets=1" : ""), outfit ?? undefined, sessionToken(data));
      if (result !== null) throw new Error(INVALID);
    },

    async setSkin({ data }, skin) {
      const result = await request(skin ? "PUT" : "DELETE", "skin", skin ?? undefined, sessionToken(data));
      if (result !== null) throw new Error(INVALID);
    },
  });
}
