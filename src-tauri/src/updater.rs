//! GitHub release update check.

use crate::models::{compare_versions, parse_version_str};
use serde::Serialize;

pub const RELEASES_PAGE: &str = "https://github.com/SiderealEmu/MCBManager/releases";
const LATEST_API: &str = "https://api.github.com/repos/SiderealEmu/MCBManager/releases/latest";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub release_url: String,
    pub release_notes: String,
    pub update_available: bool,
}

pub fn check(current: &str) -> Result<UpdateInfo, String> {
    let resp: serde_json::Value = ureq::get(LATEST_API)
        .set("User-Agent", &format!("MCBManager/{current}"))
        .set("Accept", "application/vnd.github+json")
        .timeout(std::time::Duration::from_secs(10))
        .call()
        .map_err(|e| e.to_string())?
        .into_json()
        .map_err(|e| e.to_string())?;
    let latest = resp["tag_name"].as_str().unwrap_or("").trim_start_matches(['v', 'V']).to_string();
    if latest.is_empty() {
        return Err("No release information found".into());
    }
    let cur = parse_version_str(current).unwrap_or_default();
    let new = parse_version_str(&latest).unwrap_or_default();
    Ok(UpdateInfo {
        current_version: current.to_string(),
        update_available: compare_versions(&cur, &new) < 0,
        latest_version: latest,
        release_url: resp["html_url"].as_str().unwrap_or(RELEASES_PAGE).to_string(),
        release_notes: resp["body"].as_str().unwrap_or("").to_string(),
    })
}
