//! Overlay test instances: for games that can only start from their real install folder
//! (Proton on Linux, launchers that look the game up by path, Steam DRM), a hardlink mirror
//! can't be launched. An overlay instance instead keeps ONLY the mod files, in
//! `<library>/ludora_instances/<appid>-<name>/files/` (same layout as the install folder),
//! and for one launch:
//!
//! 1. moves them into the real install (renames on the same volume: instant, nothing copied);
//!    an install file in the way is moved to `displaced/` first,
//! 2. optionally swaps folders of the game's Proton prefix (saves/settings) with the
//!    instance's own copies (`swap_prefix`, made from a copy of the real ones the first time),
//! 3. launches through Steam like the Play button,
//! 4. a watcher (`ludora __overlay_watch`) waits for the game to close and takes everything
//!    back out, so the real install is vanilla again: the Play button in Steam never sees mods.
//!
//! Every step is written to `.ludora_overlay_state.json` before the next one, so an
//! interrupted apply/restore is finished by `test_instance_restore` (or the next launch).
//! Top-level entries that appear in the install while the overlay is applied (logs and
//! config files the mods create) are treated as part of the overlay and taken out too.

use crate::instances::{self, STATE};
use crate::steam::{self, Res};
use crate::{actions, files};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn read_state(dir: &Path) -> Option<Value> {
    std::fs::read(dir.join(STATE)).ok().and_then(|b| serde_json::from_slice(&b).ok())
}

fn write_state(dir: &Path, st: &Value) -> Res<()> {
    let tmp = dir.join(format!("{STATE}.tmp"));
    std::fs::write(&tmp, serde_json::to_vec_pretty(st).unwrap()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir.join(STATE)).map_err(|e| e.to_string())
}

fn exists(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok()
}

fn mv(from: &Path, to: &Path) -> Res<()> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    std::fs::rename(from, to).map_err(|e| format!("move {} -> {}: {e}", from.display(), to.display()))
}

fn manifest(dir: &Path) -> Value {
    std::fs::read(dir.join(".ludora_instance.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null)
}

fn prefix_root(install: &Path, appid: u32) -> PathBuf {
    // <library>/steamapps/common/<game> -> <library>/steamapps/compatdata/<appid>/pfx
    install.parent().and_then(|c| c.parent()).map(|s| s.join("compatdata").join(appid.to_string()).join("pfx")).unwrap_or_default()
}

fn copy_tree(from: &Path, to: &Path) -> Res<()> {
    for e in walkdir::WalkDir::new(from).into_iter().flatten() {
        let rel = e.path().strip_prefix(from).unwrap();
        let out = to.join(rel);
        if e.file_type().is_dir() {
            std::fs::create_dir_all(&out).map_err(|er| er.to_string())?;
        } else {
            std::fs::copy(e.path(), &out).map_err(|er| format!("{}: {er}", rel.display()))?;
        }
    }
    Ok(())
}

fn top_level(install: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(install).map(|r| r.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect()).unwrap_or_default();
    v.sort();
    v
}

fn push(st: &mut Value, key: &str, item: Value) {
    st[key].as_array_mut().unwrap().push(item);
}

/// Move the overlay into the install, depth-first, merging into folders that already exist.
fn apply_dir(dir: &Path, install: &Path, rel: &Path, st: &mut Value) -> Res<()> {
    let src_dir = dir.join("files").join(rel);
    let mut entries: Vec<_> = std::fs::read_dir(&src_dir).map_err(|e| format!("{}: {e}", src_dir.display()))?.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let r = rel.join(e.file_name());
        let target = install.join(&r);
        let src = e.path();
        let src_is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
        if exists(&target) {
            if src_is_dir && target.is_dir() {
                apply_dir(dir, install, &r, st)?;
                continue;
            }
            mv(&target, &dir.join("displaced").join(&r))?;
            push(st, "displaced", json!(r));
            write_state(dir, st)?;
        }
        mv(&src, &target)?;
        push(st, "applied", json!(r));
        write_state(dir, st)?;
    }
    Ok(())
}

pub fn apply(appid: u32, dir: &Path, install: &Path) -> Res<Value> {
    if let Some(st) = read_state(dir) {
        return Ok(json!({"already_applied": true, "since": st["since"]}));
    }
    let m = manifest(dir);
    let mut st = json!({"appid": appid, "install": install, "since": steam::fmt_unix(steam::now_unix()),
        "baseline": top_level(install), "applied": [], "displaced": [], "swapped": []});
    write_state(dir, &st)?;
    apply_dir(dir, install, Path::new(""), &mut st)?;
    let pfx = prefix_root(install, appid);
    for (i, sp) in m["swap_prefix"].as_array().cloned().unwrap_or_default().iter().enumerate() {
        let Some(sp) = sp.as_str() else { continue };
        let real = pfx.join(sp);
        let mine = dir.join("prefix").join(i.to_string());
        if !exists(&mine) {
            if real.is_dir() {
                copy_tree(&real, &mine)?;
            } else {
                std::fs::create_dir_all(&mine).map_err(|e| e.to_string())?;
            }
        }
        if exists(&real) {
            mv(&real, &dir.join("prefix-real").join(i.to_string()))?;
        }
        mv(&mine, &real)?;
        push(&mut st, "swapped", json!({"path": sp, "slot": i}));
        write_state(dir, &st)?;
    }
    Ok(json!({"applied": st["applied"].as_array().map(|a| a.len()), "displaced": st["displaced"], "swapped": st["swapped"]}))
}

pub fn restore(dir: &Path) -> Res<Value> {
    let Some(mut st) = read_state(dir) else {
        return Ok(json!({"restored": false, "note": "not applied: the real install is already vanilla"}));
    };
    let appid = st["appid"].as_u64().unwrap_or(0) as u32;
    let install = PathBuf::from(st["install"].as_str().unwrap_or_default());
    if install.as_os_str().is_empty() || !install.is_dir() {
        return Err(format!("install folder {} from the overlay state is missing", install.display()));
    }
    if running(&install, appid) {
        return Err("the game is running: the overlay stays in place until it closes".into());
    }
    let mut notes: Vec<String> = Vec::new();
    // 1. prefix folders back
    let pfx = prefix_root(&install, appid);
    while let Some(sw) = st["swapped"].as_array_mut().and_then(|a| a.pop()) {
        let (sp, slot) = (sw["path"].as_str().unwrap_or_default().to_string(), sw["slot"].as_u64().unwrap_or(0));
        let real = pfx.join(&sp);
        let mine = dir.join("prefix").join(slot.to_string());
        let orig = dir.join("prefix-real").join(slot.to_string());
        if exists(&real) && !exists(&mine) {
            mv(&real, &mine)?;
        }
        if exists(&orig) && !exists(&real) {
            mv(&orig, &real)?;
        }
        write_state(dir, &st)?;
    }
    // 2. new top-level entries the mods created while applied belong to the overlay
    let baseline: Vec<String> = st["baseline"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()).unwrap_or_default();
    let applied_top: Vec<String> = st["applied"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).map(|s| s.split(['/', '\\']).next().unwrap_or("").to_string()).collect()).unwrap_or_default();
    for name in top_level(&install) {
        if !baseline.contains(&name) && !applied_top.contains(&name) {
            let r = PathBuf::from(&name);
            if exists(&dir.join("files").join(&r)) {
                notes.push(format!("{name}: new in the install and already in the overlay; left in the install"));
                continue;
            }
            mv(&install.join(&r), &dir.join("files").join(&r))?;
            notes.push(format!("{name}: created while modded, kept in the overlay"));
        }
    }
    // 3. overlay files out, newest first
    while let Some(r) = st["applied"].as_array_mut().and_then(|a| a.pop()) {
        let r = PathBuf::from(r.as_str().unwrap_or_default());
        let src = install.join(&r);
        if exists(&src) {
            let dest = dir.join("files").join(&r);
            if exists(&dest) {
                mv(&dest, &dir.join("conflicts").join(format!("{}.{}", r.display(), steam::now_unix())))?;
            }
            mv(&src, &dest)?;
        } else {
            notes.push(format!("{}: gone from the install (the game or a mod deleted it)", r.display()));
        }
        write_state(dir, &st)?;
    }
    // 4. displaced install files back
    while let Some(r) = st["displaced"].as_array_mut().and_then(|a| a.pop()) {
        let r = PathBuf::from(r.as_str().unwrap_or_default());
        let target = install.join(&r);
        if exists(&target) {
            mv(&target, &dir.join("conflicts").join(format!("{}.{}", r.display(), steam::now_unix())))?;
            notes.push(format!("{}: something else was in its place, kept in conflicts/", r.display()));
        }
        mv(&dir.join("displaced").join(&r), &target)?;
        write_state(dir, &st)?;
    }
    std::fs::remove_file(dir.join(STATE)).map_err(|e| e.to_string())?;
    Ok(json!({"restored": true, "install": install, "notes": notes}))
}

fn running(install: &Path, appid: u32) -> bool {
    !actions::game_processes(install, Some(appid)).is_empty()
}

/// Restore every applied overlay of the app (none applied: nothing to do). Refuses while it runs.
pub fn restore_app(root: &Path, appid: u32, name: Option<&str>) -> Res<Value> {
    let inst = actions::installed(root, appid).ok_or(format!("app {appid} is not installed"))?;
    if running(&inst.install_path(), appid) {
        return Err("the game is running; close it first (the watcher restores by itself after it closes)".into());
    }
    let mut out = Vec::new();
    for v in instances::list(Some(appid))["instances"].as_array().cloned().unwrap_or_default() {
        let n = v["name"].as_str().unwrap_or_default();
        if name.map(|x| x != n).unwrap_or(false) || v["applied"] != json!(true) {
            continue;
        }
        let dir = PathBuf::from(v["path"].as_str().unwrap_or_default());
        out.push(json!({"instance": n, "result": restore(&dir)?}));
    }
    Ok(json!({"appid": appid, "restored": out, "install_is_vanilla": true}))
}

pub fn launch(root: &Path, appid: u32, name: &str, dir: &Path, args: Vec<String>, wait_seconds: u64, dry_run: bool) -> Res<Value> {
    let inst = actions::installed(root, appid).ok_or(format!("app {appid} is not installed"))?;
    let install = inst.install_path();
    if running(&install, appid) {
        return Err("the game is already running; close it first".into());
    }
    for v in instances::list(Some(appid))["instances"].as_array().cloned().unwrap_or_default() {
        if v["applied"] == json!(true) && v["name"].as_str() != Some(name) {
            return Err(format!("overlay instance '{}' is still applied; test_instance_restore first", v["name"].as_str().unwrap_or("?")));
        }
    }
    if dry_run {
        let n = std::fs::read_dir(dir.join("files")).map(|r| r.count()).unwrap_or(0);
        return Ok(json!({"dry_run": true, "kind": "overlay", "top_level_entries": n, "swap_prefix": manifest(dir)["swap_prefix"],
            "plan": "move the overlay into the install, swap the prefix folders, launch through Steam, restore after the game closes"}));
    }
    if cfg!(not(windows)) && actions::steam_running().is_none() {
        return Err("Steam is not running: start it first (a bare start from here can pick another client branch)".into());
    }
    let applied = apply(appid, dir, &install)?;
    let launched = actions::launch(root, actions::LaunchReq { appid, args, mode: "steam".into(), config_index: None, wait_seconds, dry_run: false, base: None });
    if let Err(e) = &launched {
        let _ = restore(dir);
        return Err(format!("launch failed, overlay taken out again: {e}"));
    }
    let watcher = spawn_watcher(appid, name);
    Ok(json!({"kind": "overlay", "instance": name, "applied": applied, "launch": launched?, "watcher": watcher,
        "note": "the real install holds the mods until the game closes; then the watcher takes them out again (Steam's Play button = vanilla)"}))
}

fn spawn_watcher(appid: u32, name: &str) -> Value {
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(e) => return json!({"started": false, "error": e.to_string()}),
    };
    let args = ["__overlay_watch".to_string(), appid.to_string(), name.to_string()];
    #[cfg(not(windows))]
    {
        // outlive the caller (an ssh session or an MCP client ends with its processes)
        let unit = format!("ludora-overlay-{appid}-{}", steam::now_unix());
        let ok = std::process::Command::new("systemd-run")
            .args(["--user", "--collect", "--quiet", &format!("--unit={unit}"), "--setenv"])
            .arg(format!("LUDORA_HOME={}", files::data_dir().display()))
            .arg(&exe)
            .args(&args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok {
            return json!({"started": true, "unit": unit});
        }
    }
    let ok = std::process::Command::new(&exe).args(&args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().is_ok();
    json!({"started": ok})
}

fn log(appid: u32, msg: &str) {
    let d = files::data_dir().join("logs");
    let _ = std::fs::create_dir_all(&d);
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(d.join(format!("overlay-{appid}.log"))) {
        let _ = writeln!(f, "{} {msg}", steam::fmt_unix(steam::now_unix()));
    }
}

/// `ludora __overlay_watch <appid> <name>`: wait for the game to start (5 min max) and to close
/// (3 checks 10 s apart with no process), then restore.
pub fn watch(appid: u32, name: &str) -> i32 {
    let go = || -> Res<String> {
        let root = steam::steam_root()?;
        let install = actions::installed(&root, appid).ok_or("not installed")?.install_path();
        let dir = instances::path(appid, name)?;
        let sleep = |s| std::thread::sleep(std::time::Duration::from_secs(s));
        let t0 = std::time::Instant::now();
        while !running(&install, appid) {
            if t0.elapsed().as_secs() > 300 {
                restore(&dir)?;
                return Ok("the game never started: overlay taken out".into());
            }
            sleep(5);
        }
        log(appid, &format!("{name}: game running"));
        let mut idle = 0;
        while idle < 3 {
            sleep(10);
            idle = if running(&install, appid) { 0 } else { idle + 1 };
        }
        let r = restore(&dir)?;
        Ok(format!("game closed, install vanilla again: {r}"))
    };
    match go() {
        Ok(m) => {
            log(appid, &format!("{name}: {m}"));
            0
        }
        Err(e) => {
            log(appid, &format!("{name}: ERROR {e}"));
            1
        }
    }
}
