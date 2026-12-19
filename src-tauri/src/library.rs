//! Installed addon discovery and per-world pack configuration.

use crate::error::{AppError, AppResult};
use crate::fs::{join, ServerFs};
use crate::models::{addon_from_manifest, compare_versions, Addon, PackType};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

const PACK_DIRS: [(PackType, bool); 4] = [
    (PackType::Behavior, false),
    (PackType::Resource, false),
    (PackType::Behavior, true),
    (PackType::Resource, true),
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct World {
    pub name: String,
    /// Enabled behavior pack UUIDs in load order (first = highest priority).
    pub behavior: Vec<String>,
    pub resource: Vec<String>,
    /// Selected subpack folder per pack UUID; packs without a selection are absent.
    pub subpacks: HashMap<String, String>,
}

pub struct ScanResult {
    pub addons: Vec<Addon>,
    pub worlds: Vec<World>,
    pub warnings: Vec<String>,
}

pub fn scan(
    fs: &mut dyn ServerFs,
    default_uuids: &HashSet<String>,
    server_version: Option<&[i64]>,
) -> AppResult<ScanResult> {
    let mut addons = Vec::new();
    let mut warnings = Vec::new();

    for (pack_type, development) in PACK_DIRS {
        scan_dir(fs, pack_type.dir(development), pack_type, development, &mut addons, &mut warnings)?;
    }
    // Packs installed in both the normal and development folders conflict.
    let mut dup_keys: HashMap<(PackType, String), Vec<usize>> = HashMap::new();
    for (i, a) in addons.iter().enumerate() {
        if !a.uuid.is_empty() {
            dup_keys.entry((a.pack_type, a.uuid.clone())).or_default().push(i);
        }
    }
    let mut conflicting: HashMap<PackType, HashSet<String>> = HashMap::new();
    for ((pt, uuid), idxs) in &dup_keys {
        let has_dev = idxs.iter().any(|&i| addons[i].development);
        let has_normal = idxs.iter().any(|&i| !addons[i].development);
        if has_dev && has_normal {
            conflicting.entry(*pt).or_default().insert(uuid.clone());
            for &i in idxs {
                let other = idxs.iter().find(|&&j| addons[j].development != addons[i].development).copied();
                addons[i].duplicate_of = other.map(|j| addons[j].path.clone());
            }
        }
    }

    let mut worlds = read_worlds(fs)?;
    // Bedrock refuses to load a world that references a conflicting pack, so
    // drop conflicting UUIDs from every world (1.x did the same).
    for (pt, uuids) in &conflicting {
        for w in &worlds {
            remove_ids(fs, &w.name, *pt, uuids)?;
        }
    }
    if !conflicting.is_empty() {
        worlds = read_worlds(fs)?;
    }

    // Packs stored inside a world folder (what a world exported from the game
    // carries). A copy that is also installed server-wide is left out of the
    // list, since the world entry refers to both and the server-wide copy is
    // the one MCBManager manages.
    let server_wide: HashSet<(PackType, String)> = addons.iter().map(|a| (a.pack_type, a.uuid.clone())).collect();
    for w in &worlds {
        for pt in [PackType::Behavior, PackType::Resource] {
            let dir = join(&["worlds", &w.name, pt.dir(false)]);
            let mut found = Vec::new();
            scan_dir(fs, &dir, pt, false, &mut found, &mut warnings)?;
            for mut a in found {
                if !a.uuid.is_empty() && server_wide.contains(&(pt, a.uuid.clone())) {
                    continue;
                }
                a.id = a.path.clone();
                a.world = Some(w.name.clone());
                addons.push(a);
            }
        }
    }

    let installed: HashSet<String> = addons.iter().map(|a| a.uuid.clone()).collect();
    for a in &mut addons {
        a.is_default = default_uuids.contains(&a.uuid);
        a.compatible = server_version.map(|v| compare_versions(&a.min_engine_version, v) <= 0).unwrap_or(true);
        a.missing_dependencies = a
            .dependencies
            .iter()
            .filter(|d| !d.minecraft && !installed.contains(&d.id))
            .map(|d| d.id.clone())
            .collect();
        a.beta_api_dependencies =
            a.dependencies.iter().filter(|d| d.minecraft && d.beta).map(|d| d.id.clone()).collect();
    }
    addons.sort_by_key(|a| a.name.to_lowercase());
    Ok(ScanResult { addons, worlds, warnings })
}

/// Collect the packs (folders holding a manifest.json) directly inside `dir`.
fn scan_dir(
    fs: &mut dyn ServerFs,
    dir: &str,
    pack_type: PackType,
    development: bool,
    addons: &mut Vec<Addon>,
    warnings: &mut Vec<String>,
) -> AppResult<()> {
    if !fs.is_dir(dir) {
        return Ok(());
    }
    for entry in fs.list(dir)?.into_iter().filter(|e| e.is_dir) {
        let Ok(children) = fs.list(&entry.path) else { continue };
        let Some(manifest_name) =
            children.iter().find(|c| c.name.eq_ignore_ascii_case("manifest.json")).map(|c| c.name.clone())
        else {
            continue;
        };
        let manifest = match fs.read_json(&join(&[&entry.path, &manifest_name])) {
            Ok(m) => m,
            Err(e) => {
                warnings.push(format!("{}: unreadable manifest ({})", entry.path, e.message));
                continue;
            }
        };
        let icon = ["pack_icon.png", "pack_icon.jpg", "pack_icon.jpeg"]
            .iter()
            .find_map(|n| children.iter().find(|c| c.name.eq_ignore_ascii_case(n)))
            .map(|c| c.path.clone());
        if let Some(a) = addon_from_manifest(&manifest, pack_type, development, &entry.path, icon) {
            addons.push(a);
        }
    }
    Ok(())
}

/// Read every world's enabled pack lists.
pub fn read_worlds(fs: &mut dyn ServerFs) -> AppResult<Vec<World>> {
    let mut worlds = Vec::new();
    if !fs.is_dir("worlds") {
        return Ok(worlds);
    }
    for entry in fs.list("worlds")?.into_iter().filter(|e| e.is_dir) {
        let behavior = read_list(fs, &entry.name, PackType::Behavior);
        let resource = read_list(fs, &entry.name, PackType::Resource);
        let subpacks = behavior
            .iter()
            .chain(resource.iter())
            .filter_map(|v| {
                let id = entry_id(v)?;
                let sub = v.get("subpack").and_then(|s| s.as_str()).filter(|s| !s.is_empty())?;
                Some((id.to_string(), sub.to_string()))
            })
            .collect();
        worlds.push(World { behavior: pack_ids(&behavior), resource: pack_ids(&resource), subpacks, name: entry.name });
    }
    worlds.sort_by_key(|a| a.name.to_lowercase());
    Ok(worlds)
}

fn pack_ids(list: &[Value]) -> Vec<String> {
    list.iter()
        .filter_map(|v| v.get("pack_id").and_then(|p| p.as_str()).map(String::from))
        .collect()
}

fn world_file(world: &str, pt: PackType) -> String {
    join(&["worlds", world, pt.world_file()])
}

/// Read a world pack list; missing or malformed files count as empty.
pub fn read_list(fs: &mut dyn ServerFs, world: &str, pt: PackType) -> Vec<Value> {
    let path = world_file(world, pt);
    if !fs.exists(&path) {
        return vec![];
    }
    match fs.read_json(&path) {
        Ok(Value::Array(a)) => a,
        _ => vec![],
    }
}

fn write_list(fs: &mut dyn ServerFs, world: &str, pt: PackType, list: Vec<Value>) -> AppResult<()> {
    fs.write_json(&world_file(world, pt), &Value::Array(list))
}

fn ensure_world(fs: &mut dyn ServerFs, world: &str) -> AppResult<()> {
    if world.is_empty() || !fs.is_dir(&join(&["worlds", world])) {
        return Err(AppError::new("no_world", format!("World \"{world}\" was not found on the server.")));
    }
    Ok(())
}

fn entry_id(v: &Value) -> Option<&str> {
    v.get("pack_id").and_then(|p| p.as_str())
}

pub fn set_enabled(fs: &mut dyn ServerFs, world: &str, addon: &Addon, enabled: bool) -> AppResult<()> {
    ensure_world(fs, world)?;
    let mut list = read_list(fs, world, addon.pack_type);
    let present = list.iter().any(|v| entry_id(v) == Some(&addon.uuid));
    if enabled {
        if let Some(home) = addon.world.as_deref().filter(|w| *w != world) {
            return Err(AppError::new(
                "other_world",
                format!("\"{}\" is stored inside the world \"{home}\", so only that world can use it.", addon.name),
            ));
        }
        if addon.duplicate_of.is_some() {
            return Err(AppError::new(
                "duplicate",
                format!("\"{}\" is installed in both the normal and development folders. Delete one copy first.", addon.name),
            ));
        }
        if present {
            return Ok(());
        }
        list.push(json!({ "pack_id": addon.uuid, "version": addon.version }));
    } else {
        if !present {
            return Ok(());
        }
        list.retain(|v| entry_id(v) != Some(&addon.uuid));
    }
    write_list(fs, world, addon.pack_type, list)
}

/// Select a subpack (by manifest folder name) for a pack enabled in a world, or
/// clear the selection with None so Minecraft loads the pack without one.
pub fn set_subpack(fs: &mut dyn ServerFs, world: &str, addon: &Addon, subpack: Option<&str>) -> AppResult<()> {
    ensure_world(fs, world)?;
    let subpack = subpack.filter(|s| !s.is_empty());
    if let Some(s) = subpack {
        if !addon.subpacks.iter().any(|o| o.folder_name == s) {
            return Err(AppError::new("invalid", format!("\"{}\" has no subpack named \"{s}\".", addon.name)));
        }
    }
    let mut list = read_list(fs, world, addon.pack_type);
    let mut found = false;
    let mut changed = false;
    for v in list.iter_mut().filter(|v| entry_id(v) == Some(addon.uuid.as_str())) {
        found = true;
        let Some(obj) = v.as_object_mut() else { continue };
        match subpack {
            Some(s) if obj.get("subpack").and_then(|x| x.as_str()) != Some(s) => {
                obj.insert("subpack".into(), Value::String(s.into()));
                changed = true;
            }
            None if obj.remove("subpack").is_some() => changed = true,
            _ => {}
        }
    }
    if !found {
        return Err(AppError::new(
            "not_enabled",
            format!("Enable \"{}\" in {world} before choosing a subpack.", addon.name),
        ));
    }
    if changed {
        write_list(fs, world, addon.pack_type, list)?;
    }
    Ok(())
}

/// Rewrite a world's load order. UUIDs not mentioned keep their relative order at the end.
pub fn reorder(fs: &mut dyn ServerFs, world: &str, pt: PackType, order: &[String]) -> AppResult<()> {
    ensure_world(fs, world)?;
    let list = read_list(fs, world, pt);
    let mut out: Vec<Value> = Vec::with_capacity(list.len());
    let mut used = vec![false; list.len()];
    for id in order {
        if let Some(i) = list.iter().enumerate().position(|(i, v)| !used[i] && entry_id(v) == Some(id.as_str())) {
            used[i] = true;
            out.push(list[i].clone());
        }
    }
    for (i, v) in list.into_iter().enumerate() {
        if !used[i] {
            out.push(v);
        }
    }
    write_list(fs, world, pt, out)
}

pub fn remove_ids(fs: &mut dyn ServerFs, world: &str, pt: PackType, ids: &HashSet<String>) -> AppResult<()> {
    let list = read_list(fs, world, pt);
    let before = list.len();
    let kept: Vec<Value> = list.into_iter().filter(|v| entry_id(v).is_none_or(|id| !ids.contains(id))).collect();
    if kept.len() != before {
        write_list(fs, world, pt, kept)?;
    }
    Ok(())
}

/// After an addon update, point every world entry at the new version.
pub fn update_versions(fs: &mut dyn ServerFs, pt: PackType, uuid: &str, version: &[i64]) -> AppResult<()> {
    for w in read_worlds(fs)? {
        let mut list = read_list(fs, &w.name, pt);
        let mut changed = false;
        for v in list.iter_mut() {
            if entry_id(v) == Some(uuid) && v.get("version") != Some(&json!(version)) {
                v["version"] = json!(version);
                changed = true;
            }
        }
        if changed {
            write_list(fs, &w.name, pt, list)?;
        }
    }
    Ok(())
}

pub fn world_names(fs: &mut dyn ServerFs) -> AppResult<Vec<String>> {
    Ok(read_worlds(fs)?.into_iter().map(|w| w.name).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::LocalFs;

    fn pack(fs: &mut LocalFs, dir: &str, uuid: &str, deps: Value) {
        let m = json!({"format_version": 2, "header": {"name": dir, "uuid": uuid, "version": [1,0,0]}, "dependencies": deps});
        fs.write_json(&format!("behavior_packs/{dir}/manifest.json"), &m).unwrap();
    }

    #[test]
    fn enable_reorder_disable() {
        let tmp = tempfile::tempdir().unwrap();
        let mut fs = LocalFs::new(tmp.path());
        fs.mkdirs("worlds/Bedrock level").unwrap();
        pack(&mut fs, "A", "ua", json!([]));
        pack(&mut fs, "B", "ub", json!([{"uuid": "missing", "version": [1,0,0]}, {"module_name": "@minecraft/server", "version": "1.9.0-beta"}]));
        let r = scan(&mut fs, &HashSet::new(), Some(&[1, 21, 0])).unwrap();
        assert_eq!(r.addons.len(), 2);
        let a = r.addons.iter().find(|a| a.uuid == "ua").unwrap().clone();
        let b = r.addons.iter().find(|a| a.uuid == "ub").unwrap().clone();
        assert_eq!(b.missing_dependencies, vec!["missing"]);
        assert_eq!(b.beta_api_dependencies.len(), 1);

        set_enabled(&mut fs, "Bedrock level", &a, true).unwrap();
        set_enabled(&mut fs, "Bedrock level", &b, true).unwrap();
        reorder(&mut fs, "Bedrock level", PackType::Behavior, &["ub".into(), "ua".into()]).unwrap();
        let w = &scan(&mut fs, &HashSet::new(), None).unwrap().worlds[0];
        assert_eq!(w.behavior, vec!["ub", "ua"]);
        set_enabled(&mut fs, "Bedrock level", &b, false).unwrap();
        let w = &scan(&mut fs, &HashSet::new(), None).unwrap().worlds[0];
        assert_eq!(w.behavior, vec!["ua"]);
    }

    #[test]
    fn subpack_selection_per_world() {
        let tmp = tempfile::tempdir().unwrap();
        let mut fs = LocalFs::new(tmp.path());
        fs.mkdirs("worlds/W").unwrap();
        let m = json!({"header": {"name": "Tex", "uuid": "ut", "version": [1,0,0]},
                       "modules": [{"type": "resources", "uuid": "m", "version": [1,0,0]}],
                       "subpacks": [{"folder_name": "low", "name": "Low", "memory_tier": 1},
                                    {"folder_name": "high", "name": "High", "memory_tier": 2}]});
        fs.write_json("resource_packs/Tex/manifest.json", &m).unwrap();
        let r = scan(&mut fs, &HashSet::new(), None).unwrap();
        let t = r.addons[0].clone();
        assert_eq!(t.subpacks.len(), 2);

        assert_eq!(set_subpack(&mut fs, "W", &t, Some("high")).unwrap_err().code, "not_enabled");
        set_enabled(&mut fs, "W", &t, true).unwrap();
        assert_eq!(set_subpack(&mut fs, "W", &t, Some("ultra")).unwrap_err().code, "invalid");
        set_subpack(&mut fs, "W", &t, Some("high")).unwrap();
        let w = &scan(&mut fs, &HashSet::new(), None).unwrap().worlds[0];
        assert_eq!(w.subpacks.get("ut").map(String::as_str), Some("high"));
        assert_eq!(read_list(&mut fs, "W", PackType::Resource)[0]["subpack"], "high");

        set_subpack(&mut fs, "W", &t, None).unwrap();
        assert!(read_list(&mut fs, "W", PackType::Resource)[0].get("subpack").is_none());
    }

    /// Issue #1: packs stored inside a world folder are listed for that world
    /// and count as installed when checking dependencies.
    #[test]
    fn world_folder_packs() {
        let tmp = tempfile::tempdir().unwrap();
        let mut fs = LocalFs::new(tmp.path());
        fs.mkdirs("worlds/Other").unwrap();
        pack(&mut fs, "Server", "us", json!([{"uuid": "uw", "version": [1,0,0]}]));
        let wp = |name: &str, uuid: &str| json!({"header": {"name": name, "uuid": uuid, "version": [1,0,0]}});
        fs.write_json("worlds/Map/behavior_packs/Logic/manifest.json", &wp("Logic", "uw")).unwrap();
        fs.write_json("worlds/Map/resource_packs/Tex/manifest.json", &wp("Tex", "ut")).unwrap();
        // Same pack as a server-wide one: listed once (the server-wide copy).
        fs.write_json("worlds/Map/behavior_packs/ServerCopy/manifest.json", &wp("Server", "us")).unwrap();
        // Also installed as a dev pack: the dev copy is listed, and is not a "duplicate".
        fs.write_json("development_resource_packs/Tex/manifest.json", &wp("Tex dev", "ut")).unwrap();
        fs.write_json("worlds/Map/resource_packs/Sky/manifest.json", &wp("Sky", "uq")).unwrap();
        fs.write_json("worlds/Map/world_behavior_packs.json", &json!([{"pack_id": "uw", "version": [1,0,0]}])).unwrap();

        let r = scan(&mut fs, &HashSet::new(), None).unwrap();
        let by = |uuid: &str, world: Option<&str>| {
            r.addons.iter().find(|a| a.uuid == uuid && a.world.as_deref() == world).cloned()
        };
        let logic = by("uw", Some("Map")).expect("world behavior pack listed");
        assert_eq!(logic.path, "worlds/Map/behavior_packs/Logic");
        assert_eq!(logic.id, logic.path);
        assert!(by("uq", Some("Map")).is_some());
        assert!(by("ut", Some("Map")).is_none() && by("ut", None).is_some());
        assert!(r.addons.iter().all(|a| a.duplicate_of.is_none()));
        assert_eq!(r.addons.iter().filter(|a| a.uuid == "us").count(), 1);
        assert!(by("us", None).unwrap().missing_dependencies.is_empty());
        assert_eq!(r.worlds.iter().find(|w| w.name == "Map").unwrap().behavior, vec!["uw"]);

        // A world pack can only be enabled in its own world.
        assert_eq!(set_enabled(&mut fs, "Other", &logic, true).unwrap_err().code, "other_world");
        set_enabled(&mut fs, "Map", &logic, false).unwrap();
        assert!(read_worlds(&mut fs).unwrap().iter().find(|w| w.name == "Map").unwrap().behavior.is_empty());
    }

    #[test]
    fn duplicates_are_flagged_and_disabled() {
        let tmp = tempfile::tempdir().unwrap();
        let mut fs = LocalFs::new(tmp.path());
        pack(&mut fs, "A", "ua", json!([]));
        let m = json!({"header": {"name": "A dev", "uuid": "ua", "version": [1,0,0]}});
        fs.write_json("development_behavior_packs/A/manifest.json", &m).unwrap();
        fs.write_json("worlds/w/world_behavior_packs.json", &json!([{"pack_id": "ua", "version": [1,0,0]}])).unwrap();
        let r = scan(&mut fs, &HashSet::new(), None).unwrap();
        assert!(r.addons.iter().all(|a| a.duplicate_of.is_some()));
        assert!(r.worlds[0].behavior.is_empty());
    }
}
