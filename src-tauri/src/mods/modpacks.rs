//! Modrinth `.mrpack` modpack extraction and installation.

use super::install::*;
use super::types::*;
use crate::events::{self, ConsoleLineKind};
use crate::http;
use crate::paths;
use tauri::AppHandle;

pub(super) struct ZipEntry {
    name: String,
    method: u16,
    comp_size: u32,
    local_offset: u32,
}

/// Parse a ZIP central directory (little-endian records at the end
/// of the archive). Enough for .mrpack files.
pub(super) fn read_zip_entries(data: &[u8]) -> Result<Vec<ZipEntry>, String> {
    if data.len() < 22 {
        return Err("zip too small".into());
    }
    let start = data.len().saturating_sub(22 + 65536);
    let mut eocd = None;
    let mut i = data.len() - 22;
    loop {
        if data[i..i + 4] == [0x50, 0x4b, 0x05, 0x06] {
            eocd = Some(i);
            break;
        }
        if i == start {
            break;
        }
        i -= 1;
    }
    let eocd = eocd.ok_or("zip end record not found")?;
    let total = u16::from_le_bytes(data[eocd + 10..eocd + 12].try_into().unwrap()) as usize;
    let mut p = u32::from_le_bytes(data[eocd + 16..eocd + 20].try_into().unwrap()) as usize;
    let mut out = Vec::new();
    for _ in 0..total {
        if p + 46 > data.len() || data[p..p + 4] != [0x50, 0x4b, 0x01, 0x02] {
            return Err("bad zip central directory".into());
        }
        let method = u16::from_le_bytes(data[p + 10..p + 12].try_into().unwrap());
        let comp_size = u32::from_le_bytes(data[p + 20..p + 24].try_into().unwrap());
        let nlen = u16::from_le_bytes(data[p + 28..p + 30].try_into().unwrap()) as usize;
        let elen = u16::from_le_bytes(data[p + 30..p + 32].try_into().unwrap()) as usize;
        let clen = u16::from_le_bytes(data[p + 32..p + 34].try_into().unwrap()) as usize;
        let local_offset = u32::from_le_bytes(data[p + 42..p + 46].try_into().unwrap());
        if p + 46 + nlen > data.len() {
            return Err("bad zip entry name".into());
        }
        out.push(ZipEntry {
            name: String::from_utf8_lossy(&data[p + 46..p + 46 + nlen]).to_string(),
            method,
            comp_size,
            local_offset,
        });
        p += 46 + nlen + elen + clen;
    }
    Ok(out)
}

pub(super) fn extract_zip_entry(data: &[u8], e: &ZipEntry) -> Result<Vec<u8>, String> {
    let off = e.local_offset as usize;
    if off + 30 > data.len() || data[off..off + 4] != [0x50, 0x4b, 0x03, 0x04] {
        return Err("bad zip local header".into());
    }
    let nlen = u16::from_le_bytes(data[off + 26..off + 28].try_into().unwrap()) as usize;
    let elen = u16::from_le_bytes(data[off + 28..off + 30].try_into().unwrap()) as usize;
    let start = off + 30 + nlen + elen;
    let end = start + e.comp_size as usize;
    if end > data.len() {
        return Err("zip entry truncated".into());
    }
    match e.method {
        0 => Ok(data[start..end].to_vec()),
        8 => {
            use std::io::Read;
            let mut out = Vec::new();
            flate2::read::DeflateDecoder::new(&data[start..end])
                .read_to_end(&mut out)
                .map_err(|err| err.to_string())?;
            Ok(out)
        }
        m => Err(format!("unsupported zip compression method {m}")),
    }
}

/// Join a pack-relative path onto a base dir, rejecting absolute
/// paths and parent traversals (pack contents are untrusted).
pub(super) fn safe_join_rel(rel: &str) -> Option<std::path::PathBuf> {
    use std::path::Component;
    let p = std::path::Path::new(rel);
    if p.is_absolute() {
        return None;
    }
    let mut out = std::path::PathBuf::new();
    for c in p.components() {
        match c {
            Component::Normal(s) => out.push(s),
            Component::CurDir => {}
            _ => return None,
        }
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

pub(super) async fn install_modpack_from_zip(
    app: &AppHandle,
    inst_dir: &std::path::Path,
    mc_version: &str,
    zip_path: &std::path::Path,
    info: &ModVersionInfo,
) -> Result<serde_json::Value, String> {
    let data = tokio::fs::read(zip_path)
        .await
        .map_err(|e| e.to_string())?;
    let entries = read_zip_entries(&data)?;
    let index_entry = entries
        .iter()
        .find(|e| e.name == "modrinth.index.json")
        .ok_or("modpack index (modrinth.index.json) missing")?;
    let index: serde_json::Value =
        serde_json::from_slice(&extract_zip_entry(&data, index_entry)?)
            .map_err(|e| format!("bad modpack index: {e}"))?;
    let pack_name = index["name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(&info.name)
        .to_string();
    let pack_version = index["versionId"].as_str().unwrap_or_default().to_string();

    let mut installed_files = 0usize;
    let mut override_files = 0usize;
    let mut failed: Vec<String> = Vec::new();

    if let Some(files) = index["files"].as_array() {
        for f in files {
            if f["env"]["client"].as_str() == Some("unsupported") {
                continue;
            }
            let rel = f["path"].as_str().unwrap_or_default();
            let Some(dest_rel) = safe_join_rel(rel) else {
                failed.push(format!("{rel}: unsafe path"));
                continue;
            };
            let dest = inst_dir.join(&dest_rel);
            if let Some(parent) = dest.parent() {
                let _ = tokio::fs::create_dir_all(parent).await;
            }
            let sha = f["hashes"]["sha1"].as_str();
            let mut ok = false;
            if let Some(dls) = f["downloads"].as_array() {
                for dl in dls {
                    if let Some(u) = dl.as_str() {
                        if http::download_file(u, &dest, sha, None, &|_d, _t| {})
                            .await
                            .is_ok()
                        {
                            ok = true;
                            break;
                        }
                    }
                }
            }
            if ok {
                installed_files += 1;
            } else {
                failed.push(rel.to_string());
            }
        }
    }

    for e in &entries {
        let rest = e
            .name
            .strip_prefix("overrides/")
            .or_else(|| e.name.strip_prefix("client-overrides/"));
        let Some(rel) = rest else { continue };
        if rel.is_empty() {
            continue;
        }
        let Some(dest_rel) = safe_join_rel(rel) else {
            failed.push(format!("{}: unsafe path", e.name));
            continue;
        };
        match extract_zip_entry(&data, e) {
            Ok(bytes) => {
                let dest = inst_dir.join(&dest_rel);
                if let Some(parent) = dest.parent() {
                    let _ = tokio::fs::create_dir_all(parent).await;
                }
                match tokio::fs::write(&dest, &bytes).await {
                    Ok(()) => override_files += 1,
                    Err(err) => failed.push(format!("{}: {err}", e.name)),
                }
            }
            Err(err) => failed.push(format!("{}: {err}", e.name)),
        }
    }

    let marker = serde_json::json!({
        "project": info.project_id,
        "name": pack_name,
        "versionId": pack_version,
        "minecraft": mc_version,
    });
    let _ = tokio::fs::write(
        inst_dir.join(".crest-modpack.json"),
        serde_json::to_string_pretty(&marker).unwrap_or_default(),
    )
    .await;
    events::log(
        app,
        ConsoleLineKind::Ok,
        &format!("[Mods] Installed modpack {pack_name} for {mc_version} ({installed_files} files, {override_files} overrides)"),
    );
    Ok(serde_json::json!({
        "installed": pack_name,
        "for": mc_version,
        "files": installed_files,
        "overrides": override_files,
        "failed": failed,
    }))
}

/// Install a .mrpack modpack into the matching game-version
/// instance: manifest files are downloaded (SHA-1 verified) and
/// overrides/ + client-overrides/ contents extracted on top.
#[tauri::command]
pub async fn install_modpack(
    app: AppHandle,
    project: String,
    version: Option<String>,
) -> Result<serde_json::Value, String> {
    let info = pick_project_version(&project, version.as_deref(), &[]).await?;
    let mc_version = version
        .filter(|v| !v.trim().is_empty())
        .or_else(|| info.game_versions.first().cloned())
        .ok_or("Modpack does not declare a Minecraft version")?;
    let inst_dir = paths::instance_dir(&app, &mc_version);
    tokio::fs::create_dir_all(&inst_dir)
        .await
        .map_err(|e| e.to_string())?;
    let zip_path = inst_dir.join(".crest-modpack-download.zip");
    http::download_file(&info.url, &zip_path, info.sha1.as_deref(), None, &|_d, _t| {})
        .await?;
    let result = install_modpack_from_zip(&app, &inst_dir, &mc_version, &zip_path, &info).await;
    let _ = tokio::fs::remove_file(&zip_path).await;
    result
}

/// Remove a mod jar from a version's mods dir.
