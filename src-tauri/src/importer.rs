//! Importing `.mcaddon`, `.mcpack`, `.zip` files and pack folders.

use crate::error::{AppError, AppResult};
use crate::fs::{join, ServerFs, TransferEvent};
use crate::json::parse_lenient;
use crate::library;
use crate::models::{
    compare_versions, is_generic_or_placeholder_name, pack_type_from_modules, pack_type_from_name, parse_version,
    version_string, Addon, PackType, GENERIC_PACK_NAMES,
};
use serde::Serialize;
use serde_json::Value;
use std::fs::File;
use std::path::{Path, PathBuf};

pub const SUPPORTED_EXTENSIONS: [&str; 3] = ["mcaddon", "mcpack", "zip"];
const MAX_NESTING: usize = 3;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportEvent {
    pub message: Option<String>,
    /// Overall progress, 0.0 to 1.0.
    pub progress: f64,
    pub step: Option<StepProgress>,
    pub log: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepProgress {
    pub label: String,
    pub current: u64,
    pub total: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedPack {
    pub name: String,
    pub uuid: String,
    pub path: String,
    pub pack_type: PackType,
    pub development: bool,
    pub version: Vec<i64>,
    pub updated_from: Option<Vec<i64>>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub imported: Vec<ImportedPack>,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
    pub log: Vec<String>,
}

pub struct ImportContext<'a> {
    pub to_development: bool,
    pub server_version: Option<Vec<i64>>,
    pub installed: Vec<Addon>,
    pub emit: &'a dyn Fn(ImportEvent),
}

struct Progress<'a> {
    ctx: &'a ImportContext<'a>,
    log: Vec<String>,
    base: f64,
    span: f64,
    frac: f64,
}

impl<'a> Progress<'a> {
    fn send(&mut self, message: Option<String>, step: Option<StepProgress>, log: Option<String>) {
        if let Some(l) = &log {
            self.log.push(l.clone());
        }
        (self.ctx.emit)(ImportEvent { message, progress: (self.base + self.span * self.frac).min(1.0), step, log });
    }
    fn status(&mut self, frac: f64, msg: impl Into<String>) {
        self.frac = frac;
        let m = msg.into();
        self.send(Some(m.clone()), None, Some(m));
    }
    fn log(&mut self, msg: impl Into<String>) {
        self.send(None, None, Some(msg.into()));
    }
}

pub fn is_supported(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| SUPPORTED_EXTENSIONS.contains(&e.to_lowercase().as_str()))
}

/// Import a set of files and/or folders.
pub fn import_paths(fs: &mut dyn ServerFs, paths: &[PathBuf], ctx: &ImportContext) -> ImportReport {
    let mut report = ImportReport::default();
    let n = paths.len().max(1) as f64;
    let mut installed = ctx.installed.clone();
    for (i, path) in paths.iter().enumerate() {
        let mut p = Progress { ctx, log: vec![], base: i as f64 / n, span: 1.0 / n, frac: 0.0 };
        let name = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        p.status(0.0, format!("Importing {name}"));
        let result = if path.is_dir() {
            import_folder(fs, path, &mut p, &mut installed, &mut report)
        } else {
            import_archive(fs, path, &mut p, &mut installed, &mut report)
        };
        if let Err(e) = result {
            report.errors.push(format!("{name}: {}", e.message));
            p.log(format!("Failed: {}", e.message));
        }
        p.frac = 1.0;
        p.send(None, None, None);
        report.log.append(&mut p.log);
    }
    report
}

fn import_folder(
    fs: &mut dyn ServerFs,
    folder: &Path,
    p: &mut Progress,
    installed: &mut Vec<Addon>,
    report: &mut ImportReport,
) -> AppResult<()> {
    let base = folder.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "addon".into());
    p.status(0.05, "Scanning folder for packs and addon files");
    let packs = find_packs(folder, p);
    let mut archives: Vec<PathBuf> = std::fs::read_dir(folder)?
        .flatten()
        .map(|e| e.path())
        .filter(|f| f.is_file() && is_supported(f))
        .collect();
    archives.sort();
    p.log(format!("Found {} pack folder(s) and {} addon file(s)", packs.len(), archives.len()));
    if packs.is_empty() && archives.is_empty() {
        return Err(AppError::new("no_packs", "No addon packs or addon files were found in this folder."));
    }
    let total = (packs.len() + archives.len()) as f64;
    let mut done = 0.0;
    for archive in &archives {
        p.status(0.1 + 0.9 * done / total, format!("Importing {}", archive.display()));
        if let Err(e) = import_archive_inner(fs, archive, p, installed, report) {
            report.errors.push(format!("{}: {}", archive.file_name().unwrap_or_default().to_string_lossy(), e.message));
        }
        done += 1.0;
    }
    for (dir, pt) in packs {
        p.status(0.1 + 0.9 * done / total, format!("Installing {}", dir.file_name().unwrap_or_default().to_string_lossy()));
        match install_pack(fs, &dir, pt, &base, p, installed) {
            Ok(pack) => record(report, pack, p, &base),
            Err(e) => report.errors.push(format!("{}: {}", dir.display(), e.message)),
        }
        done += 1.0;
    }
    Ok(())
}

fn import_archive(
    fs: &mut dyn ServerFs,
    file: &Path,
    p: &mut Progress,
    installed: &mut Vec<Addon>,
    report: &mut ImportReport,
) -> AppResult<()> {
    let before = report.imported.len();
    import_archive_inner(fs, file, p, installed, report)?;
    if report.imported.len() == before {
        return Err(AppError::new("no_packs", "No packs were installed from this file."));
    }
    Ok(())
}

fn import_archive_inner(
    fs: &mut dyn ServerFs,
    file: &Path,
    p: &mut Progress,
    installed: &mut Vec<Addon>,
    report: &mut ImportReport,
) -> AppResult<()> {
    if !file.exists() {
        return Err(AppError::new("not_found", format!("File not found: {}", file.display())));
    }
    if !is_supported(file) {
        return Err(AppError::new("unsupported", "Unsupported file type. Use .mcaddon, .mcpack or .zip."));
    }
    let base = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "addon".into());
    let tmp = tempfile::Builder::new().prefix("mcb_import_").tempdir()?;
    p.status(p.frac.max(0.1), format!("Extracting {}", file.file_name().unwrap_or_default().to_string_lossy()));
    extract_zip(file, tmp.path()).map_err(|e| AppError::new("bad_archive", format!("Could not extract archive: {}", e.message)))?;
    extract_nested(tmp.path(), &base, p)?;
    let packs = find_packs(tmp.path(), p);
    if packs.is_empty() {
        return Err(AppError::new("no_packs", "No behavior or resource packs were found inside this file."));
    }
    p.log(format!("Detected {} pack(s)", packs.len()));
    let start = p.frac;
    let count = packs.len() as f64;
    for (i, (dir, pt)) in packs.into_iter().enumerate() {
        p.status(start + (1.0 - start) * i as f64 / count, format!("Installing {} pack {}/{}", pt.label(), i + 1, count));
        match install_pack(fs, &dir, pt, &base, p, installed) {
            Ok(pack) => record(report, pack, p, &base),
            Err(e) => report.errors.push(format!("{}: {}", dir.file_name().unwrap_or_default().to_string_lossy(), e.message)),
        }
    }
    Ok(())
}

fn record(report: &mut ImportReport, (pack, warning): (ImportedPack, Option<String>), p: &mut Progress, source: &str) {
    let verb = match &pack.updated_from {
        Some(old) => format!("Updated from v{} to v{}", version_string(old), version_string(&pack.version)),
        None => format!("Installed v{}", version_string(&pack.version)),
    };
    p.log(format!("{verb}: {} → {}", pack.name, pack.path));
    if let Some(w) = warning {
        report.warnings.push(w);
    }
    report.imported.push(ImportedPack { source: source.to_string(), ..pack });
}

/// Extract a zip safely: entries can't escape `dest`, and `\` separators are honored.
pub fn extract_zip(file: &Path, dest: &Path) -> AppResult<()> {
    let mut archive = zip::ZipArchive::new(File::open(file)?)?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let raw = entry.name().replace('\\', "/");
        let mut target = dest.to_path_buf();
        let mut ok = true;
        for part in raw.split('/') {
            match part {
                "" | "." => {}
                ".." => ok = false,
                p if p.contains(':') => ok = false,
                p => target.push(p),
            }
        }
        if !ok || target == dest {
            continue;
        }
        if entry.is_dir() || raw.ends_with('/') {
            std::fs::create_dir_all(&target)?;
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = File::create(&target)?;
        std::io::copy(&mut entry, &mut out)?;
    }
    Ok(())
}

/// Zip `src` so that its contents sit under a top-level `top/` folder.
pub fn zip_dir(src: &Path, dest_zip: &Path, top: &str) -> AppResult<()> {
    let mut zw = zip::ZipWriter::new(File::create(dest_zip)?);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zw.add_directory(format!("{top}/"), opts)?;
    for (abs, rel) in crate::fs::walk_files(src) {
        zw.start_file(format!("{top}/{rel}"), opts)?;
        std::io::copy(&mut File::open(abs)?, &mut zw)?;
    }
    zw.finish()?;
    Ok(())
}

fn zip_has_manifest(file: &Path) -> bool {
    let Ok(f) = File::open(file) else { return false };
    let Ok(mut ar) = zip::ZipArchive::new(f) else { return false };
    (0..ar.len()).any(|i| {
        ar.by_index(i).map(|e| e.name().replace('\\', "/").to_lowercase().ends_with("manifest.json")).unwrap_or(false)
    })
}

fn files_with_ext(dir: &Path, exts: &[&str]) -> Vec<PathBuf> {
    crate::fs::walk_files(dir)
        .into_iter()
        .map(|(abs, _)| abs)
        .filter(|f| {
            f.extension().and_then(|e| e.to_str()).is_some_and(|e| exts.contains(&e.to_lowercase().as_str()))
        })
        .collect()
}

/// `.mcaddon` files contain `.mcpack` files (which are zips themselves).
fn extract_nested(root: &Path, base: &str, p: &mut Progress) -> AppResult<()> {
    for depth in 1..=MAX_NESTING + 1 {
        let mut nested = files_with_ext(root, &["mcpack", "mcaddon"]);
        nested.extend(files_with_ext(root, &["zip"]).into_iter().filter(|z| zip_has_manifest(z)));
        if nested.is_empty() {
            return Ok(());
        }
        if depth > MAX_NESTING {
            return Err(AppError::new(
                "too_nested",
                format!("This addon has more than {MAX_NESTING} nested layers. It may be corrupted or packaged incorrectly."),
            ));
        }
        for file in nested {
            let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let lower = stem.to_lowercase();
            let folder = if GENERIC_PACK_NAMES.contains(&lower.as_str()) {
                if lower.contains("resource") || lower == "rp" {
                    format!("{base}_RP")
                } else if lower.contains("behav") || lower == "bp" {
                    format!("{base}_BP")
                } else {
                    format!("{base}_{stem}")
                }
            } else {
                stem.clone()
            };
            let parent = file.parent().unwrap_or(root).to_path_buf();
            let mut dest = parent.join(&folder);
            let mut n = 1;
            while dest.exists() {
                dest = parent.join(format!("{folder}_{n}"));
                n += 1;
            }
            p.log(format!("Extracting nested {} (layer {depth})", file.file_name().unwrap_or_default().to_string_lossy()));
            std::fs::create_dir_all(&dest)?;
            if let Err(e) = extract_zip(&file, &dest) {
                p.log(format!("Skipped unreadable nested pack: {}", e.message));
            }
            let _ = std::fs::remove_file(&file);
        }
    }
    Ok(())
}

/// Find every folder containing a recognizable pack manifest.
fn find_packs(root: &Path, p: &mut Progress) -> Vec<(PathBuf, PackType)> {
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        let entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        if let Some(manifest) = entries.iter().find(|e| {
            e.is_file() && e.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("manifest.json"))
        }) {
            match detect_pack_type(manifest, &dir) {
                Ok(Some(pt)) => {
                    found.push((dir.clone(), pt));
                    continue; // Don't look for packs inside a pack.
                }
                Ok(None) => p.log(format!(
                    "Skipped {}: not a behavior or resource pack",
                    dir.file_name().unwrap_or_default().to_string_lossy()
                )),
                Err(e) => p.log(format!("Skipped unreadable manifest in {}: {}", dir.display(), e.message)),
            }
        }
        for e in entries {
            if e.is_dir() {
                stack.push(e);
            }
        }
    }
    found.sort();
    found
}

fn read_manifest(path: &Path) -> AppResult<Value> {
    Ok(parse_lenient(&std::fs::read_to_string(path)?)?)
}

fn detect_pack_type(manifest_path: &Path, dir: &Path) -> AppResult<Option<PackType>> {
    let manifest = read_manifest(manifest_path)?;
    let modules: Vec<String> = manifest
        .get("modules")
        .and_then(|m| m.as_array())
        .map(|a| a.iter().filter_map(|m| m.get("type")?.as_str().map(|s| s.to_lowercase())).collect())
        .unwrap_or_default();
    if modules.iter().any(|m| m == "world_template" || m == "skin_pack") {
        return Ok(None);
    }
    if let Some(pt) = pack_type_from_modules(&manifest) {
        return Ok(Some(pt));
    }
    let name = dir.file_name().unwrap_or_default().to_string_lossy();
    if let Some(pt) = pack_type_from_name(&name) {
        return Ok(Some(pt));
    }
    if ["functions", "scripts", "entities", "loot_tables", "trading", "recipes"].iter().any(|d| dir.join(d).is_dir()) {
        return Ok(Some(PackType::Behavior));
    }
    if ["textures", "sounds", "models", "font", "particles"].iter().any(|d| dir.join(d).is_dir()) {
        return Ok(Some(PackType::Resource));
    }
    Ok(None)
}

/// Strip Minecraft `§` formatting codes and make a filesystem-safe folder name.
pub fn folder_name_for(name: &str, pt: PackType, base: &str) -> String {
    let mut clean = String::new();
    let mut chars = name.chars();
    while let Some(c) = chars.next() {
        if c == '§' {
            chars.next();
        } else {
            clean.push(c);
        }
    }
    let chosen = if is_generic_or_placeholder_name(&clean) {
        match pt {
            PackType::Behavior => format!("{base}_BP"),
            PackType::Resource => format!("{base}_RP"),
        }
    } else {
        clean
    };
    let safe: String =
        chosen.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' { c } else { '_' }).collect();
    let safe = safe.trim().replace(' ', "_");
    if safe.is_empty() { "unnamed_pack".into() } else { safe }
}

fn install_pack(
    fs: &mut dyn ServerFs,
    dir: &Path,
    pt: PackType,
    base: &str,
    p: &mut Progress,
    installed: &mut Vec<Addon>,
) -> AppResult<(ImportedPack, Option<String>)> {
    let dev = p.ctx.to_development;
    let manifest = read_manifest(&dir.join("manifest.json")).or_else(|_| {
        let alt = std::fs::read_dir(dir)?
            .flatten()
            .find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case("manifest.json"))
            .map(|e| e.path())
            .ok_or_else(|| AppError::msg("manifest.json is missing"))?;
        read_manifest(&alt)
    })?;
    let header = manifest.get("header").cloned().unwrap_or(Value::Null);
    let uuid = header.get("uuid").and_then(|u| u.as_str()).unwrap_or("").to_string();
    let raw_name = header.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string();
    let version = header.get("version").and_then(parse_version).unwrap_or_else(|| vec![1, 0, 0]);
    let min_engine = header.get("min_engine_version").and_then(parse_version);

    let folder = folder_name_for(&raw_name, pt, base);
    let display_name = if crate::models::is_placeholder_name(&raw_name) { folder.clone() } else { raw_name.clone() };

    let warning = match (min_engine.as_ref(), p.ctx.server_version.as_ref()) {
        (Some(min), Some(server)) if compare_versions(min, server) > 0 => Some(format!(
            "{display_name} requires Minecraft {} but the server runs {}. It may not work correctly.",
            version_string(min),
            version_string(server)
        )),
        _ => None,
    };

    let dest_base = pt.dir(dev);
    fs.mkdirs(dest_base)?;

    // Same UUID already installed in this folder type: treat as an update.
    let mut updated_from = None;
    if !uuid.is_empty() {
        let existing: Vec<Addon> =
            installed.iter().filter(|a| a.uuid == uuid && a.pack_type == pt && a.development == dev).cloned().collect();
        for old in existing {
            p.log(format!("Replacing existing v{} at {}", version_string(&old.version), old.path));
            fs.delete_tree(&old.path)?;
            installed.retain(|a| a.path != old.path);
            updated_from = Some(old.version.clone());
        }
    }

    let mut dest = join(&[dest_base, &folder]);
    let mut n = 1;
    while fs.exists(&dest) {
        let same = fs
            .read_json(&join(&[&dest, "manifest.json"]))
            .ok()
            .and_then(|m| m["header"]["uuid"].as_str().map(String::from))
            .is_some_and(|u| !uuid.is_empty() && u == uuid);
        if same {
            fs.delete_tree(&dest)?;
            break;
        }
        dest = join(&[dest_base, &format!("{folder}_{n}")]);
        n += 1;
    }

    let emit = p.ctx.emit;
    let events = |ev: TransferEvent| match ev {
        TransferEvent::Log(l) => emit(ImportEvent { message: None, progress: -1.0, step: None, log: Some(l) }),
        TransferEvent::Progress { label, current, total } => emit(ImportEvent {
            message: None,
            progress: -1.0,
            step: Some(StepProgress { label, current, total }),
            log: None,
        }),
    };
    fs.upload_dir(dir, &dest, &events)?;

    if let Some(old) = &updated_from {
        if compare_versions(old, &version) != 0 {
            library::update_versions(fs, pt, &uuid, &version)?;
            p.log("Updated the version in worlds that had this pack enabled".to_string());
        }
    }

    if let Some(a) = crate::models::addon_from_manifest(&manifest, pt, dev, &dest, None) {
        installed.push(a);
    }
    Ok((
        ImportedPack {
            name: display_name,
            uuid,
            path: dest,
            pack_type: pt,
            development: dev,
            version,
            updated_from,
            source: String::new(),
        },
        warning,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::LocalFs;
    use serde_json::json;
    use std::io::Write;

    fn write_pack_zip(path: &Path, entries: &[(&str, String)]) {
        let mut zw = zip::ZipWriter::new(File::create(path).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        for (name, body) in entries {
            zw.start_file(*name, opts).unwrap();
            zw.write_all(body.as_bytes()).unwrap();
        }
        zw.finish().unwrap();
    }

    fn manifest(name: &str, uuid: &str, module: &str, version: [i64; 3]) -> String {
        json!({"format_version": 2, "header": {"name": name, "uuid": uuid, "version": version},
               "modules": [{"type": module, "uuid": format!("{uuid}-m"), "version": version}]})
        .to_string()
    }

    #[test]
    fn imports_mcaddon_with_nested_mcpacks_and_updates() {
        let work = tempfile::tempdir().unwrap();
        let server = tempfile::tempdir().unwrap();
        let mut fs = LocalFs::new(server.path());

        let bp = work.path().join("behavior.mcpack");
        write_pack_zip(&bp, &[("manifest.json", manifest("pack.name", "b1", "data", [1, 0, 0]))]);
        let rp = work.path().join("Cool RP.mcpack");
        write_pack_zip(&rp, &[("textures\\a.txt", "x".into()), ("manifest.json", manifest("§aCool RP", "r1", "resources", [1, 0, 0]))]);
        let addon = work.path().join("Cool.mcaddon");
        {
            let mut zw = zip::ZipWriter::new(File::create(&addon).unwrap());
            let opts = zip::write::SimpleFileOptions::default();
            for f in [&bp, &rp] {
                zw.start_file(f.file_name().unwrap().to_string_lossy(), opts).unwrap();
                zw.write_all(&std::fs::read(f).unwrap()).unwrap();
            }
            zw.finish().unwrap();
        }

        let emit = |_e: ImportEvent| {};
        let ctx = ImportContext { to_development: false, server_version: None, installed: vec![], emit: &emit };
        let report = import_paths(&mut fs, std::slice::from_ref(&addon), &ctx);
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        let mut paths: Vec<_> = report.imported.iter().map(|p| p.path.clone()).collect();
        paths.sort();
        assert_eq!(paths, vec!["behavior_packs/Cool_BP", "resource_packs/Cool_RP"]);
        assert!(fs.exists("resource_packs/Cool_RP/textures/a.txt"));

        // Re-import a newer version: replaces in place and bumps world references.
        fs.write_json("worlds/w/world_behavior_packs.json", &json!([{"pack_id": "b1", "version": [1, 0, 0]}])).unwrap();
        write_pack_zip(&bp, &[("manifest.json", manifest("pack.name", "b1", "data", [1, 1, 0]))]);
        let installed = library::scan(&mut fs, &Default::default(), None).unwrap().addons;
        let ctx = ImportContext { to_development: false, server_version: Some(vec![1, 20, 0]), installed, emit: &emit };
        let report = import_paths(&mut fs, &[bp], &ctx);
        assert_eq!(report.imported[0].updated_from, Some(vec![1, 0, 0]));
        let w = fs.read_json("worlds/w/world_behavior_packs.json").unwrap();
        assert_eq!(w[0]["version"], json!([1, 1, 0]));
    }

    /// Issue #2: a big decrypted resource pack (Actions & Stuff) hung the 1.x
    /// import and its manifest then crashed 1.x on startup. Mimic its shape:
    /// format_version 3 with string versions, a list min_engine_version with
    /// string parts, comments, subpacks and thousands of files.
    #[test]
    fn imports_large_pack_with_unusual_manifest() {
        let work = tempfile::tempdir().unwrap();
        let server = tempfile::tempdir().unwrap();
        let mut fs = LocalFs::new(server.path());
        let manifest = r#"{
            // decrypted pack
            "format_version": 3,
            "header": {"name": "Actions & Stuff", "uuid": "as-rp", "version": "1.9.2",
                       "min_engine_version": ["1", "21", "40"]},
            "modules": [{"type": "resources", "uuid": "as-rp-m", "version": "1.9.2"}],
            "subpacks": [{"folder_name": "lite", "name": "Lite", "memory_tier": 1}],
            "metadata": {"authors": [{"name": "Oreville"}]},
        }"#;
        let mut entries: Vec<(String, String)> = vec![("Actions & Stuff/manifest.json".into(), manifest.into())];
        for i in 0..3000 {
            entries.push((format!("Actions & Stuff/textures/d{}/t{i}.png", i % 40), "x".repeat(200)));
        }
        let pack = work.path().join("Actions & Stuff.mcpack");
        let refs: Vec<(&str, String)> = entries.iter().map(|(n, b)| (n.as_str(), b.clone())).collect();
        write_pack_zip(&pack, &refs);

        let emit = |_e: ImportEvent| {};
        let ctx = ImportContext { to_development: false, server_version: Some(vec![1, 21, 50]), installed: vec![], emit: &emit };
        let started = std::time::Instant::now();
        let report = import_paths(&mut fs, &[pack], &ctx);
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert!(started.elapsed().as_secs() < 30, "import took {:?}", started.elapsed());

        fs.mkdirs("worlds/w").unwrap();
        let scan = library::scan(&mut fs, &Default::default(), Some(&[1, 21, 50])).unwrap();
        let a = &scan.addons[0];
        assert_eq!((a.name.as_str(), a.version.clone(), a.min_engine_version.clone()), ("Actions & Stuff", vec![1, 9, 2], vec![1, 21, 40]));
        assert!(a.compatible);
        assert_eq!(a.author, "Oreville");
        assert_eq!(a.subpacks.len(), 1);
        assert_eq!(crate::fs::count_files(&server.path().join(&a.path), None), 3001);
        library::set_enabled(&mut fs, "w", a, true).unwrap();
    }

    #[test]
    fn rejects_zip_slip() {
        let work = tempfile::tempdir().unwrap();
        let z = work.path().join("evil.zip");
        write_pack_zip(&z, &[("../../evil.txt", "x".into()), ("ok/manifest.json", "{}".into())]);
        let out = work.path().join("out");
        extract_zip(&z, &out).unwrap();
        assert!(!work.path().join("evil.txt").exists());
        assert!(out.join("ok/manifest.json").exists());
    }

    #[test]
    fn folder_names() {
        assert_eq!(folder_name_for("§l§6Gold Tools!", PackType::Behavior, "x"), "Gold_Tools_");
        assert_eq!(folder_name_for("pack.name", PackType::Resource, "My Addon"), "My_Addon_RP");
    }
}
