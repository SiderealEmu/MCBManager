//! Addon data model and manifest parsing.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PackType {
    Behavior,
    Resource,
}

impl PackType {
    pub fn world_file(self) -> &'static str {
        match self {
            PackType::Behavior => "world_behavior_packs.json",
            PackType::Resource => "world_resource_packs.json",
        }
    }
    pub fn dir(self, development: bool) -> &'static str {
        match (self, development) {
            (PackType::Behavior, false) => "behavior_packs",
            (PackType::Resource, false) => "resource_packs",
            (PackType::Behavior, true) => "development_behavior_packs",
            (PackType::Resource, true) => "development_resource_packs",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            PackType::Behavior => "behavior",
            PackType::Resource => "resource",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dependency {
    /// uuid, module_name or name, whichever the manifest gives.
    pub id: String,
    pub version: String,
    pub minecraft: bool,
    pub beta: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Subpack {
    pub folder_name: String,
    pub name: String,
    pub memory_tier: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Addon {
    /// Unique key: the server-relative folder path.
    pub id: String,
    pub uuid: String,
    pub name: String,
    pub description: String,
    pub version: Vec<i64>,
    pub pack_type: PackType,
    pub development: bool,
    /// Server-relative path such as `behavior_packs/MyAddon_BP`.
    pub path: String,
    pub folder_name: String,
    pub icon_path: Option<String>,
    pub min_engine_version: Vec<i64>,
    pub author: String,
    pub url: String,
    pub license: String,
    pub format_version: String,
    pub dependencies: Vec<Dependency>,
    pub subpacks: Vec<Subpack>,
    pub capabilities: Vec<String>,
    // Computed by the library on every scan.
    pub is_default: bool,
    pub compatible: bool,
    pub missing_dependencies: Vec<String>,
    pub beta_api_dependencies: Vec<String>,
    /// Path of the copy with the same UUID in the opposite (normal/dev) folder.
    pub duplicate_of: Option<String>,
    /// Set for packs stored inside a world (`worlds/<world>/behavior_packs/...`):
    /// only that world can load them.
    pub world: Option<String>,
}

pub fn version_string(v: &[i64]) -> String {
    v.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(".")
}

/// Parse `[1,2,3]`, `"1.2.3"` or a number into version parts.
pub fn parse_version(v: &Value) -> Option<Vec<i64>> {
    match v {
        Value::Array(items) => {
            let parts: Vec<i64> = items
                .iter()
                .filter_map(|p| p.as_i64().or_else(|| p.as_str().and_then(leading_int)))
                .collect();
            if parts.is_empty() { None } else { Some(parts) }
        }
        Value::String(s) => parse_version_str(s),
        Value::Number(n) => n.as_i64().map(|n| vec![n]),
        _ => None,
    }
}

pub fn parse_version_str(s: &str) -> Option<Vec<i64>> {
    let parts: Vec<i64> = s
        .trim()
        .trim_start_matches(['v', 'V'])
        .split('.')
        .map_while(leading_int)
        .collect();
    if parts.is_empty() { None } else { Some(parts) }
}

fn leading_int(s: &str) -> Option<i64> {
    let digits: String = s.trim().chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

/// Compare versions, padding to three parts. Returns -1, 0 or 1.
pub fn compare_versions(a: &[i64], b: &[i64]) -> i32 {
    let len = a.len().max(b.len()).max(3);
    for i in 0..len {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x < y {
            return -1;
        }
        if x > y {
            return 1;
        }
    }
    0
}

fn value_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(items) => items
            .iter()
            .map(|i| match i {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .collect::<Vec<_>>()
            .join("."),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn str_field(v: &Value, key: &str) -> String {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("").trim().to_string()
}

pub fn dependency_from(v: &Value) -> Option<Dependency> {
    let id = [str_field(v, "uuid"), str_field(v, "module_name"), str_field(v, "name")]
        .into_iter()
        .find(|s| !s.is_empty())?;
    let lower = |k: &str| str_field(v, k).to_lowercase();
    let minecraft = lower("uuid").contains("minecraft")
        || lower("module_name").contains("minecraft")
        || lower("name") == "minecraft";
    let version = v.get("version").map(value_text).unwrap_or_default();
    let beta = version.to_lowercase().contains("beta");
    Some(Dependency { id, version, minecraft, beta })
}

/// Names that are localization keys or templates rather than real names.
pub fn is_placeholder_name(name: &str) -> bool {
    let lower = name.trim().to_lowercase();
    lower.starts_with("pack.")
        || name.contains('%')
        || name.starts_with("{{")
        || name.starts_with('$')
        || matches!(lower.as_str(), "" | "unknown" | "unknown pack")
}

pub const GENERIC_PACK_NAMES: &[&str] = &[
    "resource", "resources", "resource_pack", "resource pack", "behavior", "behaviors",
    "behaviour", "behaviours", "behavior_pack", "behavior pack", "behaviour_pack",
    "behaviour pack", "bp", "rp", "pack", "unnamed_pack",
];

pub fn is_generic_or_placeholder_name(name: &str) -> bool {
    GENERIC_PACK_NAMES.contains(&name.trim().to_lowercase().as_str()) || is_placeholder_name(name)
}

/// Build an addon from manifest JSON. `path` is server-relative.
pub fn addon_from_manifest(
    manifest: &Value,
    pack_type: PackType,
    development: bool,
    path: &str,
    icon_path: Option<String>,
) -> Option<Addon> {
    let header = manifest.get("header")?;
    let metadata = manifest.get("metadata").cloned().unwrap_or(Value::Null);
    let folder_name = path.rsplit('/').next().unwrap_or(path).to_string();

    let mut name = str_field(header, "name");
    if is_placeholder_name(&name) {
        name = folder_name.clone();
    }
    let mut description = str_field(header, "description");
    if description.to_lowercase().starts_with("pack.") {
        description.clear();
    }

    let mut author = str_field(header, "author");
    if author.is_empty() {
        if let Some(first) = metadata.get("authors").and_then(|a| a.as_array()).and_then(|a| a.first()) {
            author = match first {
                Value::String(s) => s.clone(),
                Value::Object(_) => str_field(first, "name"),
                _ => String::new(),
            };
        }
    }
    let pick = |k: &str| {
        let h = str_field(header, k);
        if h.is_empty() { str_field(&metadata, k) } else { h }
    };

    let dependencies = manifest
        .get("dependencies")
        .and_then(|d| d.as_array())
        .map(|a| a.iter().filter_map(dependency_from).collect())
        .unwrap_or_default();
    let subpacks = manifest
        .get("subpacks")
        .and_then(|d| d.as_array())
        .map(|a| {
            a.iter()
                .map(|s| Subpack {
                    folder_name: str_field(s, "folder_name"),
                    name: str_field(s, "name"),
                    memory_tier: s.get("memory_tier").and_then(|m| m.as_i64()),
                })
                .collect()
        })
        .unwrap_or_default();
    let capabilities = manifest
        .get("capabilities")
        .and_then(|d| d.as_array())
        .map(|a| a.iter().filter_map(|c| c.as_str().map(String::from)).collect())
        .unwrap_or_default();

    Some(Addon {
        id: path.to_string(),
        uuid: str_field(header, "uuid"),
        name,
        description,
        version: header.get("version").and_then(parse_version).unwrap_or_else(|| vec![1, 0, 0]),
        pack_type,
        development,
        path: path.to_string(),
        folder_name,
        icon_path,
        min_engine_version: header
            .get("min_engine_version")
            .and_then(parse_version)
            .unwrap_or_else(|| vec![1, 0, 0]),
        author,
        url: pick("url"),
        license: pick("license"),
        format_version: manifest.get("format_version").map(value_text).unwrap_or_default(),
        dependencies,
        subpacks,
        capabilities,
        is_default: false,
        compatible: true,
        missing_dependencies: vec![],
        beta_api_dependencies: vec![],
        duplicate_of: None,
        world: None,
    })
}

/// Detect pack type from manifest modules. Returns None if inconclusive.
pub fn pack_type_from_modules(manifest: &Value) -> Option<PackType> {
    for module in manifest.get("modules")?.as_array()? {
        let t = module.get("type").and_then(|t| t.as_str()).unwrap_or("").to_lowercase();
        match t.as_str() {
            "data" | "script" | "client_data" | "javascript" => return Some(PackType::Behavior),
            "resources" | "interface" => return Some(PackType::Resource),
            _ => {}
        }
    }
    None
}

/// Fallback pack type detection from the folder name.
pub fn pack_type_from_name(dir_name: &str) -> Option<PackType> {
    let lower = dir_name.to_lowercase();
    if ["bp", "behavior", "behaviour"].iter().any(|p| lower.contains(p)) {
        return Some(PackType::Behavior);
    }
    if ["rp", "resource"].iter().any(|p| lower.contains(p)) {
        return Some(PackType::Resource);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn versions() {
        assert_eq!(parse_version(&json!("1.20.81")), Some(vec![1, 20, 81]));
        assert_eq!(parse_version(&json!([1, 2])), Some(vec![1, 2]));
        assert_eq!(compare_versions(&[1, 21], &[1, 20, 81]), 1);
        assert_eq!(compare_versions(&[1, 0, 0], &[1]), 0);
    }

    #[test]
    fn dependency_classification() {
        let d = dependency_from(&json!({"module_name": "@minecraft/server", "version": "1.12.0-beta"})).unwrap();
        assert!(d.minecraft && d.beta);
        let d = dependency_from(&json!({"uuid": "abc", "version": [1, 0, 0]})).unwrap();
        assert!(!d.minecraft && d.version == "1.0.0");
    }

    #[test]
    fn manifest_parsing() {
        let m = json!({
            "format_version": 2,
            "header": {"name": "pack.name", "uuid": "u1", "version": [1, 2, 3], "min_engine_version": [1, 21, 0]},
            "modules": [{"type": "data"}],
            "metadata": {"authors": ["Steve"]}
        });
        let a = addon_from_manifest(&m, PackType::Behavior, false, "behavior_packs/Cool_BP", None).unwrap();
        assert_eq!(a.name, "Cool_BP");
        assert_eq!(a.author, "Steve");
        assert_eq!(pack_type_from_modules(&m), Some(PackType::Behavior));
    }
}
