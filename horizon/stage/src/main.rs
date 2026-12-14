//! Stages Horizon's source with the instance's native mods, then compiles the game, as Horizon's own launcher does
//! (horizon-rust/horizon launcher/src/native_mods.rs `pipeline`, native_mods/api.rs, native_mods/dependencies.rs;
//! MIT, Copyright (c) 2026 Ludovic Marie and the Horizon contributors). Mixin content goes through horizon-mixins;
//! `[api]` trait mods become path crates that a generated `horizon-native-game` package hands to
//! `horizon_client::entry::main_with`.
//! shortcut: no `trait_method` injections, no post-build steps or `[[crate]]` checks against Horizon's lock, no
//! retry without a failing mod; port them from the same files when mods need them.
//!
//!   horizon-stage --source DIR --mods DIR --out DIR --mixins BIN --target-dir DIR
//!
//! Errors go to stderr: horizon-mixins' JSON diagnostic as it printed it, else a line starting with `error`.
use semver::{Version, VersionReq};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const MANIFEST: &str = "horizon-mixin.toml";
const PACKAGE: &str = "horizon-native-game";
const GAME: &str = "crates/native-game";

struct Bundle {
    id: String,
    version: String,
    dir: PathBuf,
    /// The `[api]` package folder, relative to `dir`.
    api: Option<String>,
    /// Anything for horizon-mixins: tables other than `mod`, `compatibility`, `api`, `dependencies`.
    mixins_content: bool,
    dependencies: Vec<Dependency>,
}

struct Dependency {
    id: String,
    requirement: VersionReq,
    optional: bool,
}

struct Args {
    source: PathBuf,
    mods: PathBuf,
    out: PathBuf,
    mixins: PathBuf,
    target_dir: PathBuf,
}

fn main() -> ExitCode {
    match args().and_then(|a| run(&a)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn args() -> Result<Args, String> {
    let mut map = HashMap::new();
    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        let v = it.next().ok_or_else(|| format!("error: {k} needs a value"))?;
        map.insert(k, PathBuf::from(v));
    }
    let mut take = |k: &str| map.remove(k).ok_or_else(|| format!("error: missing {k}"));
    Ok(Args { source: take("--source")?, mods: take("--mods")?, out: take("--out")?, mixins: take("--mixins")?, target_dir: take("--target-dir")? })
}

fn run(a: &Args) -> Result<(), String> {
    if !a.source.join("Cargo.toml").is_file() {
        // Builds installed before the plugin built native mods have no source.
        let build = a.source.parent().unwrap_or(&a.source);
        return Err(format!("error: this Horizon build has no source to build mods with: delete {} to download it again", build.join(".installed").display()));
    }
    let bundles = bundles(&a.mods)?;
    let order = resolve(&bundles)?;
    let fresh = a.out.with_extension("new");
    let _ = fs::remove_dir_all(&fresh);
    if bundles.iter().any(|b| b.mixins_content) {
        let incoming = a.out.with_extension("incoming");
        let _ = fs::remove_dir_all(&incoming);
        for b in bundles.iter().filter(|b| b.mixins_content) {
            copy_dir(&b.dir, &incoming.join(&b.id))?;
            strip(&incoming.join(&b.id).join(MANIFEST))?;
        }
        let out = Command::new(&a.mixins)
            .arg("apply").arg("--workspace").arg(&a.source).arg("--mods").arg(&incoming).arg("--out").arg(&fresh)
            .output()
            .map_err(|e| format!("error: could not start horizon-mixins: {e}"))?;
        let _ = fs::remove_dir_all(&incoming);
        if !out.status.success() {
            // Its diagnostic as it is: the launcher shows its `message`.
            return Err(String::from_utf8_lossy(&out.stderr).into_owned());
        }
    } else {
        copy_dir(&a.source, &fresh)?;
    }
    for b in bundles.iter().filter(|b| !b.mixins_content) {
        if b.dir.join("data").is_dir() {
            copy_dir(&b.dir.join("data"), &fresh.join("native-data").join(&b.id))?;
        }
    }
    let has_api = bundles.iter().any(|b| b.api.is_some());
    if has_api {
        // Offline metadata below resolves every target, including packages not fetched for this host.
        cargo(&["fetch", "--locked"], &a.source.join("Cargo.toml"), None)?;
        stage_api(&fresh, &bundles, &order)?;
        // Adds the path packages to Cargo.lock, so the locked build accepts them.
        cargo(&["metadata", "--offline", "--format-version", "1"], &fresh.join("Cargo.toml"), None)?;
    }
    sync(&fresh, &a.out)?;
    let _ = fs::remove_dir_all(&fresh);
    let package = if has_api { PACKAGE } else { "horizon-client" };
    let args = ["build", "--locked", "--profile", "fast", "-p", package, "--bin", "horizon-client", "--target-dir"];
    cargo(&args, &a.out.join("Cargo.toml"), Some(&a.target_dir))?;
    // Beside the game, as Horizon's launcher writes it: the game lists these mods as built and turns on the hooks
    // that only a build with mods runs (world drawing).
    let info = a.target_dir.join("fast").join("native-mods.json");
    fs::write(&info, build_info(&bundles)).map_err(|e| format!("error: {}: {e}", info.display()))
}

/// `native-mods.json`: the mods the game was built with, `{"profile": "fast", "mods": [{"id", "version"}]}`.
fn build_info(bundles: &[Bundle]) -> String {
    let json = |s: &str| {
        let mut out = String::from('"');
        for c in s.chars() {
            match c {
                '"' | '\\' => out.extend(['\\', c]),
                c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
                c => out.push(c),
            }
        }
        out + "\""
    };
    let mods: Vec<String> = bundles.iter().map(|b| format!("{{\"id\":{},\"version\":{}}}", json(&b.id), json(&b.version))).collect();
    format!("{{\"profile\":\"fast\",\"mods\":[{}]}}\n", mods.join(","))
}

/// `cargo <args> [target dir] --manifest-path <manifest>`, its output passed through.
fn cargo(args: &[&str], manifest: &Path, target_dir: Option<&Path>) -> Result<(), String> {
    let mut c = Command::new("cargo");
    c.args(args);
    if let Some(t) = target_dir {
        c.arg(t);
    }
    c.arg("--manifest-path").arg(manifest);
    if args[0] == "metadata" {
        c.stdout(std::process::Stdio::null());
    }
    let status = c.status().map_err(|e| format!("error: could not start cargo: {e}"))?;
    // cargo already printed why on stderr; this line only names the command.
    status.success().then_some(()).ok_or_else(|| format!("cargo {} failed ({status})", args[0]))
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 100 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn read(path: &Path) -> Result<toml::Table, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("error: {}: {e}", path.display()))?;
    text.parse().map_err(|e| format!("error: {}: {e}", path.display()))
}

fn write(path: &Path, value: &toml::Table) -> Result<(), String> {
    let text = toml::to_string(value).map_err(|e| format!("error: {}: {e}", path.display()))?;
    fs::write(path, text).map_err(|e| format!("error: {}: {e}", path.display()))
}

/// Removes the launcher-only tables before horizon-mixins reads the manifest.
fn strip(path: &Path) -> Result<(), String> {
    let mut m = read(path)?;
    if m.remove("api").is_some() | m.remove("dependencies").is_some() {
        write(path, &m)?;
    }
    Ok(())
}

/// The bundles in `dir` (each a folder with `horizon-mixin.toml`), by folder name.
fn bundles(dir: &Path) -> Result<Vec<Bundle>, String> {
    let mut dirs: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| format!("error: {}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join(MANIFEST).is_file())
        .collect();
    dirs.sort();
    dirs.into_iter().map(|d| bundle(&d)).collect()
}

fn bundle(dir: &Path) -> Result<Bundle, String> {
    let path = dir.join(MANIFEST);
    let m = read(&path)?;
    let field = |k: &str| m.get("mod").and_then(|t| t.get(k)).and_then(toml::Value::as_str).map(String::from);
    let id = field("id").ok_or_else(|| format!("error: {}: [mod] needs an id", path.display()))?;
    if !valid_id(&id) {
        return Err(format!("error: {}: invalid mod id {id:?}", path.display()));
    }
    let version = field("version").ok_or_else(|| format!("error: {}: [mod] needs a version", path.display()))?;
    let api = m.get("api").map(|t| api_folder(dir, t)).transpose()?;
    let mixins_content = m.keys().any(|k| !["mod", "compatibility", "api", "dependencies"].contains(&k.as_str()));
    let dependencies = parse_dependencies(&id, m.get("dependencies"))?;
    Ok(Bundle { id, version, dir: dir.to_owned(), api, mixins_content, dependencies })
}

/// The `[api] path`: a folder inside the bundle with a Cargo.toml.
fn api_folder(dir: &Path, table: &toml::Value) -> Result<String, String> {
    let manifest = dir.join(MANIFEST).display().to_string();
    if !table.as_table().is_some_and(|t| t.len() == 1 && t.contains_key("path")) {
        return Err(format!("error: {manifest}: [api] accepts only path"));
    }
    let folder = table.get("path").and_then(toml::Value::as_str).ok_or_else(|| format!("error: {manifest}: [api] needs a path"))?;
    let root = dir.canonicalize().map_err(|e| format!("error: {}: {e}", dir.display()))?;
    let resolved = dir.join(folder).canonicalize().map_err(|e| format!("error: {manifest}: [api] path {folder:?}: {e}"))?;
    if Path::new(folder).is_absolute() || !resolved.starts_with(&root) || !resolved.join("Cargo.toml").is_file() {
        return Err(format!("error: {manifest}: [api] path must be a folder in the bundle with Cargo.toml"));
    }
    Ok(folder.to_owned())
}

fn parse_dependencies(owner: &str, value: Option<&toml::Value>) -> Result<Vec<Dependency>, String> {
    let Some(value) = value else { return Ok(vec![]) };
    let bad = |target: &str, why: &str| format!("error: {owner}: dependency {target}: {why}");
    let table = value.as_table().ok_or_else(|| bad("[dependencies]", "expected a table"))?;
    table
        .iter()
        .map(|(id, v)| {
            if !valid_id(id) {
                return Err(bad(id, "invalid mod id"));
            }
            let (req, optional) = match v {
                toml::Value::String(s) => (s.as_str(), false),
                toml::Value::Table(t) if t.keys().all(|k| k == "version" || k == "optional") => (
                    t.get("version").and_then(toml::Value::as_str).ok_or_else(|| bad(id, "version must be a string"))?,
                    match t.get("optional") {
                        Some(o) => o.as_bool().ok_or_else(|| bad(id, "optional must be a boolean"))?,
                        None => false,
                    },
                ),
                toml::Value::Table(_) => return Err(bad(id, "only version and optional are accepted")),
                _ => return Err(bad(id, "expected a version string or table")),
            };
            Ok(Dependency { id: id.clone(), requirement: VersionReq::parse(req).map_err(|e| bad(id, &e.to_string()))?, optional })
        })
        .collect()
}

/// Bundle indices with every mod after the mods it depends on.
fn resolve(mods: &[Bundle]) -> Result<Vec<usize>, String> {
    let mut ids = HashMap::new();
    for (i, m) in mods.iter().enumerate() {
        if ids.insert(m.id.as_str(), i).is_some() {
            return Err(format!("error: duplicate native mod id {:?}", m.id));
        }
    }
    let mut edges = vec![vec![]; mods.len()];
    for (i, m) in mods.iter().enumerate() {
        for d in &m.dependencies {
            let Some(&t) = ids.get(d.id.as_str()) else {
                if d.optional {
                    continue;
                }
                return Err(format!("error: {} requires missing mod {}", m.id, d.id));
            };
            let other = &mods[t];
            if m.api.is_none() || other.api.is_none() {
                return Err(format!("error: {} depends on {}, which has no [api] package", m.id, d.id));
            }
            // A `[mod] version` may leave out minor and patch, as Cargo's requirements do.
            let padded = match other.version.matches('.').count() {
                0 => format!("{}.0.0", other.version),
                1 => format!("{}.0", other.version),
                _ => other.version.clone(),
            };
            let v = Version::parse(&padded).map_err(|e| format!("error: {}: invalid version {:?}: {e}", other.id, other.version))?;
            if !d.requirement.matches(&v) {
                return Err(format!("error: {} requires {} {}, but installed version is {}", m.id, d.id, d.requirement, other.version));
            }
            edges[i].push(t);
        }
    }
    let mut done = vec![false; mods.len()];
    let mut order = vec![];
    while order.len() < mods.len() {
        let next = (0..mods.len()).find(|&i| !done[i] && edges[i].iter().all(|&d| done[d]));
        let Some(next) = next else {
            let left: Vec<_> = (0..mods.len()).filter(|&i| !done[i]).map(|i| mods[i].id.as_str()).collect();
            return Err(format!("error: mod dependency cycle among {}", left.join(", ")));
        };
        done[next] = true;
        order.push(next);
    }
    Ok(order)
}

fn path_dep(path: &str) -> toml::Value {
    toml::Value::Table(toml::Table::from_iter([("path".into(), path.into())]))
}

fn package_name(manifest: &toml::Table, path: &Path) -> Result<String, String> {
    manifest
        .get("package")
        .and_then(|p| p.get("name"))
        .and_then(toml::Value::as_str)
        .map(String::from)
        .ok_or_else(|| format!("error: {}: missing package name", path.display()))
}

/// Adds the `[api]` packages and the generated `horizon-native-game` to the staged workspace.
fn stage_api(stage: &Path, bundles: &[Bundle], order: &[usize]) -> Result<(), String> {
    let mods: Vec<&Bundle> = order.iter().map(|&i| &bundles[i]).filter(|b| b.api.is_some()).collect();
    let mut packages = HashMap::new();
    for b in &mods {
        let path = b.dir.join(b.api.as_ref().expect("filtered")).join("Cargo.toml");
        packages.insert(b.id.as_str(), package_name(&read(&path)?, &path)?);
    }
    let mut deps = toml::Table::new();
    for name in ["horizon-client", "horizon-threads", "horizon-mods"] {
        deps.insert(name.into(), path_dep(&format!("../{name}")));
    }
    if let Some(client) = deps.get_mut("horizon-client").and_then(toml::Value::as_table_mut) {
        client.insert("default-features".into(), false.into());
    }
    let mut members = vec![];
    for (i, b) in mods.iter().enumerate() {
        let relative = format!("native-api/{}", b.id);
        let dest = stage.join(&relative);
        copy_dir(&b.dir.join(b.api.as_ref().expect("filtered")), &dest)?;
        let path = dest.join("Cargo.toml");
        let mut manifest = read(&path)?;
        let package = package_name(&manifest, &path)?;
        let missing = || format!("error: {}: missing horizon-client dependency", path.display());
        let dependency = manifest
            .get_mut("dependencies")
            .and_then(toml::Value::as_table_mut)
            .ok_or_else(missing)?
            .iter_mut()
            .find(|(k, v)| *k == "horizon-client" || v.get("package").and_then(toml::Value::as_str) == Some("horizon-client"))
            .ok_or_else(missing)?
            .1;
        let mut rewritten = path_dep("../../crates/horizon-client");
        if let (Some(old), Some(new)) = (dependency.as_table(), rewritten.as_table_mut()) {
            for key in ["package", "features", "default-features"] {
                if let Some(v) = old.get(key) {
                    new.insert(key.into(), v.clone());
                }
            }
        }
        // The game's features are the generated package's to choose, so no mod turns them back on.
        if let Some(new) = rewritten.as_table_mut() {
            new.insert("default-features".into(), false.into());
        }
        *dependency = rewritten;
        let enabled = rewrite_dependencies(b, &mut manifest, &packages)?;
        write(&path, &manifest)?;
        let mut dep = toml::Table::new();
        dep.insert("path".into(), format!("../../{relative}").into());
        dep.insert("package".into(), package.into());
        if !enabled.is_empty() {
            dep.insert("features".into(), toml::Value::Array(enabled.into_iter().map(toml::Value::String).collect()));
        }
        deps.insert(format!("mod_{i}"), toml::Value::Table(dep));
        members.push(relative);
    }
    // Beside horizon-client, so its build script (stack size and icon on Windows) finds `packaging/`.
    let game = stage.join(GAME);
    fs::create_dir_all(game.join("src")).map_err(|e| e.to_string())?;
    let mut manifest = toml::Table::new();
    manifest.insert(
        "package".into(),
        toml::Value::Table(toml::Table::from_iter([
            ("name".into(), PACKAGE.into()),
            ("version".into(), "0.1.0".into()),
            ("edition".into(), "2024".into()),
            ("publish".into(), false.into()),
            ("build".into(), "../horizon-client/build.rs".into()),
        ])),
    );
    let client = read(&stage.join("crates/horizon-client/Cargo.toml"))?;
    if let Some(d) = client.get("build-dependencies") {
        manifest.insert("build-dependencies".into(), d.clone());
    }
    let windows = toml::Table::from_iter([("build-dependencies".into(), toml::Value::Table(toml::Table::from_iter([("winresource".into(), "0.1".into())])))]);
    manifest.insert("target".into(), toml::Value::Table(toml::Table::from_iter([("cfg(windows)".into(), toml::Value::Table(windows))])));
    manifest.insert(
        "bin".into(),
        toml::Value::Array(vec![toml::Value::Table(toml::Table::from_iter([("name".into(), "horizon-client".into()), ("path".into(), "src/main.rs".into())]))]),
    );
    manifest.insert("dependencies".into(), toml::Value::Table(deps));
    manifest.insert("features".into(), toml::Value::Table(toml::Table::from_iter([("default".into(), toml::Value::Array(vec!["horizon-client/default".into()]))])));
    write(&game.join("Cargo.toml"), &manifest)?;
    let ids: Vec<&str> = mods.iter().map(|b| b.id.as_str()).collect();
    let named = fs::read_to_string(stage.join("crates/horizon-client/src/mod_api.rs")).is_ok_and(|t| t.contains("pub fn name_mods("));
    fs::write(game.join("src/main.rs"), main_rs(&ids, named)).map_err(|e| e.to_string())?;
    let root = stage.join("Cargo.toml");
    let mut workspace = read(&root)?;
    let list = workspace
        .get_mut("workspace")
        .and_then(|w| w.get_mut("members"))
        .and_then(toml::Value::as_array_mut)
        .ok_or("error: Horizon's workspace has no members")?;
    members.push(GAME.into());
    list.extend(members.into_iter().map(toml::Value::String));
    write(&root, &workspace)
}

/// Adds `b`'s mod dependencies as path dependencies on their staged packages; optional ones become features.
/// Returns the features to turn on from the game's side (optional mods that are present).
fn rewrite_dependencies(b: &Bundle, manifest: &mut toml::Table, packages: &HashMap<&str, String>) -> Result<Vec<String>, String> {
    let mut enabled = vec![];
    for d in &b.dependencies {
        let id = &d.id;
        let conflict = || format!("error: {}: dependency {id} conflicts with its Cargo manifest", b.id);
        let deps = manifest.entry("dependencies").or_insert_with(|| toml::Value::Table(toml::Table::new())).as_table_mut().ok_or_else(conflict)?;
        if deps.keys().any(|k| k.replace('-', "_") == id.replace('-', "_")) {
            return Err(conflict());
        }
        let package = packages.get(id.as_str());
        if let Some(package) = package {
            let mut entry = toml::Table::from_iter([("path".into(), format!("../{id}").into()), ("package".into(), package.clone().into())]);
            if d.optional {
                entry.insert("optional".into(), true.into());
            }
            deps.insert(id.clone(), toml::Value::Table(entry));
        }
        if d.optional {
            let features = manifest.entry("features").or_insert_with(|| toml::Value::Table(toml::Table::new())).as_table_mut().ok_or_else(conflict)?;
            if features.contains_key(id) {
                return Err(conflict());
            }
            let entries = if package.is_some() {
                enabled.push(id.clone());
                vec![toml::Value::String(format!("dep:{id}"))]
            } else {
                vec![]
            };
            features.insert(id.clone(), toml::Value::Array(entries));
        }
    }
    Ok(enabled)
}

/// The generated executable's `main`, mirroring crates/horizon-client/src/main.rs with the trait mods passed in.
fn main_rs(ids: &[&str], named: bool) -> String {
    let entries: String = (0..ids.len()).map(|i| format!("        mod_{i}::hooks(),\n")).collect();
    let naming = if named { format!("    horizon_client::mod_api::name_mods(&{ids:?});\n") } else { String::new() };
    format!(
        r#"//! Generated by TNLauncher's horizon plugin.
#![forbid(unsafe_code)]

#[global_allocator]
static ALLOCATOR: horizon_threads::Allocator = horizon_threads::ALLOCATOR;

static MOD_API_LEVEL: [u8; horizon_mods::api_level::MARK.len()] = horizon_mods::api_level::MARK;

fn main() {{
    std::hint::black_box(&MOD_API_LEVEL);
    let mods: horizon_client::mod_api::Mods = vec![
{entries}    ].into();
{naming}    horizon_client::entry::main_with(mods);
}}
"#
    )
}

/// Copies `from` into `to`, files only; links are left out (horizon-mixins refuses them).
fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    fs::create_dir_all(to).map_err(|e| format!("error: {}: {e}", to.display()))?;
    for e in fs::read_dir(from).map_err(|e| format!("error: {}: {e}", from.display()))? {
        let e = e.map_err(|e| e.to_string())?;
        let kind = e.file_type().map_err(|e| e.to_string())?;
        let dest = to.join(e.file_name());
        if kind.is_dir() {
            copy_dir(&e.path(), &dest)?;
        } else if kind.is_file() {
            fs::copy(e.path(), &dest).map_err(|err| format!("error: {}: {err}", dest.display()))?;
        }
    }
    Ok(())
}

/// Every file under `dir`, relative, sorted.
fn files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
        for e in fs::read_dir(dir).map_err(|e| format!("error: {}: {e}", dir.display()))? {
            let e = e.map_err(|e| e.to_string())?;
            let kind = e.file_type().map_err(|e| e.to_string())?;
            if kind.is_dir() {
                walk(root, &e.path(), out)?;
            } else if kind.is_file() {
                out.push(e.path().strip_prefix(root).expect("under root").to_owned());
            }
        }
        Ok(())
    }
    let mut out = vec![];
    walk(dir, dir, &mut out)?;
    out.sort();
    Ok(out)
}

/// Makes `to` hold `from`'s files, writing only the changed ones (with a fresh time), so cargo recompiles only what
/// the mods changed.
fn sync(from: &Path, to: &Path) -> Result<(), String> {
    let new = files(from)?;
    let old = if to.is_dir() { files(to)? } else { vec![] };
    for name in &new {
        let (src, dest) = (from.join(name), to.join(name));
        if fs::read(&dest).ok() != fs::read(&src).ok() {
            fs::create_dir_all(dest.parent().unwrap_or(to)).map_err(|e| e.to_string())?;
            fs::copy(&src, &dest)
                .and_then(|_| fs::File::options().write(true).open(&dest))
                .and_then(|f| f.set_modified(std::time::SystemTime::now()))
                .map_err(|e| format!("error: {}: {e}", dest.display()))?;
        }
    }
    for name in old {
        if new.binary_search(&name).is_err() {
            let _ = fs::remove_file(to.join(name));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("horizon-stage-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn mod_dir(root: &Path, id: &str, version: &str, extra: &str) {
        let d = root.join(id);
        fs::create_dir_all(d.join("api/src")).unwrap();
        fs::write(d.join(MANIFEST), format!("[mod]\nid = '{id}'\nversion = '{version}'\n[compatibility]\n[api]\npath = 'api'\n{extra}")).unwrap();
        fs::write(d.join("api/Cargo.toml"), format!("[package]\nname = '{id}-api'\nversion = '0.1.0'\n[dependencies]\nhorizon-client = '0.1'\n")).unwrap();
    }

    #[test]
    fn orders_mods_after_their_dependencies() {
        let d = dir("order");
        mod_dir(&d, "a_demo", "0.1.0", "[dependencies]\nb_hud = '^0.1'\n");
        mod_dir(&d, "b_hud", "0.1", "");
        let found = bundles(&d).unwrap();
        assert_eq!(resolve(&found).unwrap(), [1, 0]);
        assert!(!found[0].mixins_content && found[0].api.as_deref() == Some("api"));
        mod_dir(&d, "b_hud", "0.2.0", "");
        assert!(resolve(&bundles(&d).unwrap()).unwrap_err().contains("requires b_hud ^0.1"));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn stages_api_crates_and_the_game_package() {
        let d = dir("stage");
        let mods = d.join("mods");
        mod_dir(&mods, "hud", "0.1.0", "");
        mod_dir(&mods, "demo", "0.1.0", "[dependencies]\nhud = '^0.1'\n");
        let stage = d.join("stage");
        fs::create_dir_all(stage.join("crates/horizon-client/src")).unwrap();
        fs::write(stage.join("Cargo.toml"), "[workspace]\nmembers = ['crates/horizon-client']\n").unwrap();
        fs::write(stage.join("crates/horizon-client/Cargo.toml"), "[package]\nname = 'horizon-client'\n[build-dependencies]\nx = '1'\n").unwrap();
        fs::write(stage.join("crates/horizon-client/src/mod_api.rs"), "pub fn name_mods(").unwrap();
        let found = bundles(&mods).unwrap();
        stage_api(&stage, &found, &resolve(&found).unwrap()).unwrap();
        let ws = read(&stage.join("Cargo.toml")).unwrap();
        let members: Vec<_> = ws["workspace"]["members"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        assert_eq!(members, ["crates/horizon-client", "native-api/hud", "native-api/demo", GAME]);
        let demo = read(&stage.join("native-api/demo/Cargo.toml")).unwrap();
        assert_eq!(demo["dependencies"]["horizon-client"]["path"].as_str(), Some("../../crates/horizon-client"));
        assert_eq!(demo["dependencies"]["hud"]["package"].as_str(), Some("hud-api"));
        let game = read(&stage.join(GAME).join("Cargo.toml")).unwrap();
        assert_eq!(game["dependencies"]["mod_0"]["package"].as_str(), Some("hud-api"));
        assert_eq!(game["build-dependencies"]["x"].as_str(), Some("1"));
        let main = fs::read_to_string(stage.join(GAME).join("src/main.rs")).unwrap();
        assert!(main.contains("mod_1::hooks()") && main.contains(r#"name_mods(&["hud", "demo"])"#));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn build_info_lists_the_mods() {
        let b = |id: &str, version: &str| Bundle { id: id.into(), version: version.into(), dir: PathBuf::new(), api: None, mixins_content: true, dependencies: vec![] };
        assert_eq!(build_info(&[b("hud", "0.1.0"), b("x", "1 \"q\"")]), "{\"profile\":\"fast\",\"mods\":[{\"id\":\"hud\",\"version\":\"0.1.0\"},{\"id\":\"x\",\"version\":\"1 \\\"q\\\"\"}]}\n");
    }

    #[test]
    fn sync_writes_only_what_changed() {
        let d = dir("sync");
        let (a, b) = (d.join("a"), d.join("b"));
        fs::create_dir_all(a.join("x")).unwrap();
        fs::write(a.join("x/same"), "1").unwrap();
        fs::write(a.join("new"), "2").unwrap();
        sync(&a, &b).unwrap();
        let t = fs::metadata(b.join("x/same")).unwrap().modified().unwrap();
        fs::write(b.join("stale"), "").unwrap();
        fs::write(a.join("new"), "3").unwrap();
        sync(&a, &b).unwrap();
        assert_eq!(fs::metadata(b.join("x/same")).unwrap().modified().unwrap(), t);
        assert_eq!(fs::read_to_string(b.join("new")).unwrap(), "3");
        assert!(!b.join("stale").exists());
        fs::remove_dir_all(d).unwrap();
    }
}
