//! Test instances: a disposable copy of any installed game for mod testing, so the real
//! install is never touched.
//!
//! An instance is a mirror of the install folder built from **hardlinks** (no extra disk
//! space, created in seconds) on the same drive, under `<library>/ludora_instances/<appid>-<name>`.
//! Small text/config files are real copies, so a game rewriting its config can't change the
//! original. Ludora's file tools break the hardlink before writing into an instance
//! (copy-on-write), and deleting an instance only removes links: the original files stay.
//! Instances launch the game's own executable with SteamAppId set, so Steamworks still works.

use crate::steam::{self, Res};
use crate::{actions, files};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const MARKER: &str = ".ludora_instance.json";
const COPY_EXTS: &[&str] = &["cfg", "ini", "txt", "json", "xml", "vcfg", "vdf", "yaml", "yml", "toml", "properties", "log"];

fn registry_file() -> PathBuf {
    files::data_dir().join("instances.json")
}

fn load_registry() -> Vec<Value> {
    std::fs::read(registry_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_registry(v: &[Value]) {
    let _ = std::fs::create_dir_all(files::data_dir());
    let _ = std::fs::write(registry_file(), serde_json::to_vec_pretty(v).unwrap());
}

fn clean_name(name: &str) -> Res<String> {
    let n: String = name.trim().chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    if n.is_empty() || n.len() > 40 {
        return Err("instance name must be 1-40 letters, digits, - or _".into());
    }
    Ok(n)
}

/// Folder of an existing instance.
pub fn path(appid: u32, name: &str) -> Res<PathBuf> {
    let name = clean_name(name)?;
    load_registry()
        .iter()
        .find(|v| v["appid"].as_u64() == Some(appid as u64) && v["name"].as_str() == Some(name.as_str()))
        .and_then(|v| v["path"].as_str().map(PathBuf::from))
        .filter(|p| p.join(MARKER).is_file())
        .ok_or(format!("no test instance '{name}' for app {appid} (create it with test_instance_create)"))
}

pub fn create(root: &Path, appid: u32, name: &str, allow_copy: bool) -> Res<Value> {
    let name = clean_name(name)?;
    let inst = actions::installed(root, appid).ok_or(format!("app {appid} is not installed"))?;
    let src = inst.install_path();
    let dest = inst.library.join("ludora_instances").join(format!("{appid}-{name}"));
    if dest.exists() {
        return Err(format!("instance '{name}' already exists at {} (delete it first or pick another name)", dest.display()));
    }
    std::fs::create_dir_all(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    let (mut linked, mut copied, mut bytes, mut copied_bytes) = (0usize, 0usize, 0u64, 0u64);
    let t0 = std::time::Instant::now();
    for e in walkdir::WalkDir::new(&src).into_iter().flatten() {
        let rel = e.path().strip_prefix(&src).unwrap();
        if rel.as_os_str().is_empty() {
            continue;
        }
        let out = dest.join(rel);
        if e.file_type().is_dir() {
            std::fs::create_dir_all(&out).map_err(|er| er.to_string())?;
            continue;
        }
        let size = e.metadata().map(|m| m.len()).unwrap_or(0);
        bytes += size;
        let ext = e.path().extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
        let small_text = size < 4 * 1024 * 1024 && COPY_EXTS.contains(&ext.as_str());
        if !small_text && std::fs::hard_link(e.path(), &out).is_ok() {
            linked += 1;
            continue;
        }
        if !small_text && !allow_copy && size > 64 * 1024 * 1024 {
            let _ = std::fs::remove_dir_all(&dest);
            return Err(format!("hardlinks are not possible here (different drive or filesystem) and copying would duplicate large files like {}. Pass allow_copy=true to copy anyway.", rel.display()));
        }
        std::fs::copy(e.path(), &out).map_err(|er| format!("{}: {er}", rel.display()))?;
        copied += 1;
        copied_bytes += size;
    }
    let manifest = json!({
        "appid": appid, "name": name, "game": inst.name, "source": src, "path": dest,
        "created": steam::fmt_unix(steam::now_unix()), "buildid": inst.manifest.str("buildid"),
        "files_linked": linked, "files_copied": copied, "game_size": steam::human_size(bytes),
        "extra_disk_used": steam::human_size(copied_bytes),
    });
    std::fs::write(dest.join(MARKER), serde_json::to_vec_pretty(&manifest).unwrap()).map_err(|e| e.to_string())?;
    let mut reg = load_registry();
    reg.retain(|v| !(v["appid"].as_u64() == Some(appid as u64) && v["name"].as_str() == Some(name.as_str())));
    reg.push(json!({"appid": appid, "name": name, "game": inst.name, "path": dest, "created": manifest["created"]}));
    save_registry(&reg);
    let mut out = manifest;
    out["seconds"] = json!(t0.elapsed().as_secs_f32());
    out["next"] = json!(format!("Install mods with files_write root=instance instance={name} (the real install is untouched), then test_instance_launch app={appid} name={name}."));
    Ok(out)
}

pub fn list(appid: Option<u32>) -> Value {
    let items: Vec<Value> = load_registry()
        .into_iter()
        .filter(|v| appid.map(|a| v["appid"].as_u64() == Some(a as u64)).unwrap_or(true))
        .map(|mut v| {
            let p = PathBuf::from(v["path"].as_str().unwrap_or_default());
            v["exists"] = json!(p.join(MARKER).is_file());
            v["running"] = json!(!actions::game_processes(&p, v["appid"].as_u64().map(|x| x as u32)).is_empty());
            if is_overlay(&p) {
                v["kind"] = json!("overlay");
                v["applied"] = json!(p.join(STATE).is_file());
            }
            v
        })
        .collect();
    json!({"count": items.len(), "instances": items})
}

pub fn delete(appid: u32, name: &str) -> Res<Value> {
    let p = path(appid, name)?;
    // safety: only folders we created (marker inside, parent named ludora_instances)
    if p.parent().and_then(|x| x.file_name()).map(|n| n != "ludora_instances").unwrap_or(true) || !p.join(MARKER).is_file() {
        return Err(format!("{} does not look like a Ludora instance; refusing to delete", p.display()));
    }
    if !actions::game_processes(&p, Some(appid)).is_empty() {
        return Err("the instance is running; stop it first (test_instance_stop)".into());
    }
    if p.join(STATE).is_file() {
        return Err("this overlay instance is applied to the real install right now; test_instance_restore first".into());
    }
    std::fs::remove_dir_all(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    if let Some(parent) = p.parent() {
        let _ = std::fs::remove_dir(parent); // only succeeds when no instance is left
    }
    let name = clean_name(name)?;
    let mut reg = load_registry();
    reg.retain(|v| !(v["appid"].as_u64() == Some(appid as u64) && v["name"].as_str() == Some(name.as_str())));
    save_registry(&reg);
    Ok(json!({"deleted": p, "note": "only the instance's links and copies were removed; the real install is unchanged"}))
}

pub fn launch(root: &Path, appid: u32, name: &str, args: Vec<String>, config_index: Option<String>, wait_seconds: u64, dry_run: bool) -> Res<Value> {
    let dir = path(appid, name)?;
    if is_overlay(&dir) {
        return crate::overlay::launch(root, appid, name, &dir, args, wait_seconds, dry_run);
    }
    let mut v = actions::launch_in(root, appid, &dir, args, config_index, wait_seconds, dry_run)?;
    // CS2: launch_in already started the Ludora mod menu (tools mode)
    if appid == 730 && !dry_run {
        v["mod_menu_note"] = serde_json::json!("the Ludora mod menu is running: INS shows/hides it, its × closes it completely, it exits by itself when the game closes");
    }
    Ok(v)
}

pub fn stop(appid: u32, name: &str) -> Res<Value> {
    let dir = path(appid, name)?;
    if is_overlay(&dir) {
        // overlay files sit in the real install while applied: stop the game there
        let root = steam::steam_root()?;
        let inst = actions::installed(&root, appid).ok_or(format!("app {appid} is not installed"))?;
        let killed = actions::kill_under(&inst.install_path(), Some(appid));
        return Ok(json!({"instance": name, "killed": killed, "note": "the watcher restores the real install about 30 s after the game is gone (or call test_instance_restore)"}));
    }
    let killed = actions::kill_under(&dir, Some(appid));
    Ok(json!({"instance": name, "killed": killed}))
}

pub const STATE: &str = ".ludora_overlay_state.json";

pub fn is_overlay(dir: &Path) -> bool {
    std::fs::read(dir.join(MARKER)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).map(|v| v["kind"] == "overlay").unwrap_or(false)
}

/// Register an overlay instance (see overlay.rs): an empty folder whose `files/` holds only the
/// mod files, applied onto the real install for a launch and taken out again afterwards.
pub fn create_overlay(root: &Path, appid: u32, name: &str, swap_prefix: Vec<String>) -> Res<Value> {
    let name = clean_name(name)?;
    let inst = actions::installed(root, appid).ok_or(format!("app {appid} is not installed"))?;
    let dest = inst.library.join("ludora_instances").join(format!("{appid}-{name}"));
    if dest.exists() {
        return Err(format!("instance '{name}' already exists at {} (delete it first or pick another name)", dest.display()));
    }
    for sp in &swap_prefix {
        if sp.contains("..") || sp.starts_with('/') || sp.is_empty() {
            return Err(format!("swap_prefix entries are folders relative to the game's Proton prefix (pfx/), got '{sp}'"));
        }
    }
    std::fs::create_dir_all(dest.join("files")).map_err(|e| format!("{}: {e}", dest.display()))?;
    let manifest = json!({
        "appid": appid, "name": name, "game": inst.name, "kind": "overlay", "source": inst.install_path(), "path": dest,
        "created": steam::fmt_unix(steam::now_unix()), "buildid": inst.manifest.str("buildid"), "swap_prefix": swap_prefix,
    });
    std::fs::write(dest.join(MARKER), serde_json::to_vec_pretty(&manifest).unwrap()).map_err(|e| e.to_string())?;
    let mut reg = load_registry();
    reg.retain(|v| !(v["appid"].as_u64() == Some(appid as u64) && v["name"].as_str() == Some(name.as_str())));
    reg.push(json!({"appid": appid, "name": name, "game": inst.name, "path": dest, "created": manifest["created"]}));
    save_registry(&reg);
    let mut out = manifest;
    out["next"] = json!(format!("Put the mod files in {}/files (same layout as the install folder; files_write root=instance instance={name} writes there), then test_instance_launch app={appid} name={name}.", dest.display()));
    Ok(out)
}

/// The folder file tools see as `instance:<name>`: the overlay's files/ for overlay instances.
pub fn files_path(appid: u32, name: &str) -> Res<PathBuf> {
    let p = path(appid, name)?;
    Ok(if is_overlay(&p) { p.join("files") } else { p })
}
