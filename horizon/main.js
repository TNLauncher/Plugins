// @ts-check
// Horizon (github.com/horizon-rust/horizon), Minecraft: Java Edition rewritten in Rust, as a TNLauncher game runtime.
// Follows Horizon's Launch API (docs/api/launch.md): horizon-prepare builds the game's resources from the player's
// own Minecraft files, then horizon-client starts with the account on stdin.
/** @typedef {import("../packages/plugin-api").TN} TN */
/** @typedef {import("../packages/plugin-api").Runtime} Runtime */
/** @typedef {import("../packages/plugin-api").RuntimeContext} RuntimeContext */

const RELEASES = "https://api.github.com/repos/horizon-rust/horizon/releases?per_page=50";
/** Game releases are named "Nightly 2026-11-01 · c9d474d"; the launcher's own are "Horizon launcher 0.2.36". */
const NIGHTLY = /^Nightly (\d{4}-\d{2}-\d{2}) · ([0-9a-f]{7,40})$/;
/** horizon-mixins as Horizon's own launcher pins it (launcher/src/native_mods.rs `MIXINS_REV`). */
const MIXINS_GIT = "https://github.com/horizon-rust/horizon-mixins";
const MIXINS_REV = "5a64af938ec86b00d53d16a408aabc0038fb3e57";
/** `stage/`'s version: bump it with stage/Cargo.toml's whenever the helper changes, so builds install the new one. */
const STAGE_VERSION = "0.1.1";
// shortcut: every build so far pins 26.3; read research-lock.json at the build's commit once one pins another version.
const MINECRAFT = "26.3";

/**
 * @typedef {{ name: string; browser_download_url: string; digest?: string | null }} Asset
 * @typedef {{ name: string; tag_name: string; assets: Asset[] }} Release
 */

/**
 * The archive Horizon publishes for a platform; its top folder has the same name.
 * @param {string} os
 * @param {string} arch
 */
export function platform(os, arch) {
  /** @type {Record<string, string | undefined>} */
  const names = { "linux x86_64": "horizon-linux-x86_64", "macos aarch64": "horizon-macos-arm64", "macos x86_64": "horizon-macos-x64", "windows x86_64": "horizon-windows-x64" };
  const name = names[`${os} ${arch}`];
  if (!name) throw new Error(`Horizon has no build for ${os} ${arch}`);
  return { folder: name, archive: os === "linux" ? `${name}.tar.gz` : `${name}.zip`, exe: os === "windows" ? ".exe" : "" };
}

/**
 * Game builds among GitHub releases, newest first, one per build (the moving `nightly` tag repeats a dated one at times).
 * @param {Release[]} releases
 */
export function builds(releases) {
  /** @type {Map<string, Release>} */
  const out = new Map();
  for (const r of releases) {
    const m = NIGHTLY.exec(r.name ?? "");
    if (m && !out.has(`${m[1]}-${m[2]}`)) out.set(`${m[1]}-${m[2]}`, r);
  }
  return [...out].map(([id, release]) => ({ id, release })).sort((a, b) => (a.id < b.id ? 1 : -1));
}

/** @param {TN} tn */
async function releases(tn) {
  const res = await tn.net.fetch(RELEASES, { headers: { Accept: "application/vnd.github+json" } });
  if (!res.ok) throw new Error(`GitHub answered ${res.status}`);
  return /** @type {Release[]} */ (res.json());
}

/**
 * The build's archive and its source (for native mods), each with the SHA-256 GitHub keeps as `digest`.
 * @param {Release[]} list
 * @param {RuntimeContext} ctx
 */
export function files(list, ctx) {
  const build = builds(list).find((b) => b.id === ctx.version);
  if (!build) throw new Error(`Horizon ${ctx.version} is no longer on GitHub (nightlies are kept about a week). Create the instance again with a newer build.`);
  return [platform(ctx.os, ctx.arch).archive, "horizon-source.tar.gz"].map((name) => {
    const asset = build.release.assets.find((a) => a.name === name);
    const sha256 = asset?.digest?.startsWith("sha256:") ? asset.digest.slice(7) : null;
    if (!asset || !sha256) throw new Error(`Horizon ${ctx.version} has no checked ${name}`);
    return { url: asset.browser_download_url, filename: asset.name, sha256, extract: true };
  });
}

/**
 * Steps that compile Horizon with the instance's native mods (docs/native-mods.md), as Horizon's launcher does:
 * `stage/` (horizon-stage, this plugin's own Rust helper) applies mixin bundles with horizon-mixins, adds `[api]` trait
 * mods as crates of a generated game package, and compiles it. Returns the game it builds.
 * Every mod builds on the instance's commit: their `horizon_revision` pins are dropped, as Horizon's launcher does for
 * mods that use only hook points (horizon-mixins refuses a pin that isn't the source's).
 * shortcut: no NATIVE_HOOKS_API check; stage/src/main.rs lists what else its port leaves out.
 * @param {string} version a build id, `<date>-<commit>`
 * @param {string} instance
 * @param {string[]} mods `.hnmod` files in `horizon-native-mods/`
 * @param {string} exe
 */
export function nativeBuild(version, instance, mods, exe) {
  const work = `native/${instance}`;
  const mixins = `tools/bin/horizon-mixins${exe}`;
  const stage = `tools/stage-${STAGE_VERSION}/bin/horizon-stage${exe}`;
  return {
    steps: [
      {
        title: "Building horizon-mixins (once)",
        program: "", tool: /** @type {const} */ ("cargo"), creates: mixins,
        args: ["install", "--locked", "--git", MIXINS_GIT, "--rev", MIXINS_REV, "--root", "${runtime}/tools", "horizon-mixins-cli"],
      },
      {
        title: "Building horizon-stage (once)",
        program: "", tool: /** @type {const} */ ("cargo"), creates: stage,
        args: [
          "install", "--locked", "--path", "${plugin}/stage", "--root", `\${runtime}/tools/stage-${STAGE_VERSION}`,
          "--target-dir", "${runtime}/tools/stage-target",
        ],
      },
      {
        title: "Unpacking native mods",
        program: "",
        unpack: {
          files: mods.map((m) => `horizon-native-mods/${m}`),
          into: `${work}/mods`,
          dropLines: { file: "horizon-mixin.toml", prefix: "horizon_revision" },
        },
      },
      {
        title: "Building Horizon with native mods (their code runs with your rights)",
        program: stage,
        args: [
          "--source", `\${runtime}/horizon-${version.slice(11, 18)}`, // the source archive's top folder: horizon-<short commit>
          "--mods", `\${runtime}/${work}/mods/mixins`, "--out", `\${runtime}/${work}/stage`,
          "--mixins", `\${runtime}/${mixins}`, "--target-dir", `\${runtime}/${work}/target`,
        ],
      },
    ],
    program: `${work}/target/fast/horizon-client${exe}`,
  };
}

/**
 * Prepare when the resources are missing or were made by another preparer, then start the game.
 * @param {Parameters<Runtime["launch"]>[0]} ctx
 * @param {string[]} mods native mods to build the game with; none plays the release's game
 */
export function launch(ctx, mods = []) {
  const { folder, exe } = platform(ctx.os, ctx.arch);
  const prepared = "${runtime}/prepared";
  const native = mods.length ? nativeBuild(ctx.version, ctx.instance, mods, exe) : null;
  return {
    serverJar: true,
    steps: [
      ...(native?.steps ?? []),
      {
        title: "Preparing Horizon from your Minecraft",
        program: `${folder}/horizon-prepare${exe}`,
        check: ["--check", "--output", prepared],
        args: [
          "--prepare", "--complete", "--progress", "json", "--output", prepared,
          "--server-jar", "${mc.serverJar}", "--version-json", "${mc.versionJson}", "--client-jar", "${mc.clientJar}",
          "--libraries-dir", "${mc.libraries}", "--assets-dir", "${mc.assets}", "--java-home", "${javaHome}",
        ],
        progress: /** @type {const} */ ("json"),
      },
    ],
    game: {
      program: native?.program ?? `${folder}/horizon-client${exe}`,
      args: [
        "--resources", prepared, "--game-dir", "${instance}", "--home", "${instance}",
        "--width", String(ctx.width), "--height", String(ctx.height),
        ...(ctx.fullscreen ? ["--fullscreen"] : []),
        ...(ctx.world ? ["--quickPlaySingleplayer", ctx.world] : []),
        "--session-stdin",
      ],
      session: /** @type {const} */ ("stdin"),
    },
  };
}

/** @param {TN} tn */
export function activate(tn) {
  tn.runtimes.register({
    versions: async () => builds(await releases(tn)).map((b) => ({ id: b.id, minecraft: MINECRAFT, stable: false })),
    install: async (ctx) => ({ files: files(await releases(tn), ctx) }),
    launch: async (ctx) => launch(ctx, (await tn.instances.files(ctx.instance, "horizon-native-mods")).filter((f) => f.endsWith(".hnmod"))),
  });
}
