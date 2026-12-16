//! High-level operations an agent asks for: status, library, game details, launching,
//! process control, Steam client actions, workshop items and launch options.

use crate::steam::{self, InstalledApp, Res};
use crate::{engine, files, vdf};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use sysinfo::{ProcessesToUpdate, System};

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
const DETACHED: u32 = 0x00000008 | 0x00000200; // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP

// ---------------------------------------------------------------- app lookup

/// Accepts an app id (number or numeric string) or a (partial) name.
pub fn resolve_app(root: &Path, v: &Value) -> Res<u32> {
    if let Some(n) = v.as_u64() {
        return Ok(n as u32);
    }
    let s = v.as_str().ok_or("app must be an app id or a game name")?.trim();
    if let Ok(n) = s.parse::<u32>() {
        return Ok(n);
    }
    let q = s.to_lowercase();
    let norm = |x: &str| x.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let qn = norm(&q);
    let installed = steam::installed_apps(root);
    if let Some(a) = installed.iter().find(|a| a.name.to_lowercase() == q || norm(&a.name) == qn) {
        return Ok(a.appid);
    }
    let hits: Vec<&InstalledApp> = installed.iter().filter(|a| norm(&a.name).contains(&qn)).collect();
    if hits.len() == 1 {
        return Ok(hits[0].appid);
    }
    if hits.len() > 1 {
        let c: Vec<String> = hits.iter().map(|a| format!("{} ({})", a.name, a.appid)).collect();
        return Err(format!("'{s}' matches several installed apps: {}. Pass the app id.", c.join(", ")));
    }
    // not installed: search the user's library names in appinfo
    let acc = steam::current_account(root);
    let lib: Vec<u32> = acc.map(|a| steam::library_cache_appids(root, a)).unwrap_or_default();
    let found: Vec<(u32, String)> = steam::with_appinfo(root, |m| {
        let mut exact = Vec::new();
        let mut part = Vec::new();
        for id in &lib {
            if let Some(n) = steam::app_name_from_info(m.get(id)) {
                if norm(&n) == qn {
                    exact.push((*id, n));
                } else if norm(&n).contains(&qn) {
                    part.push((*id, n));
                }
            }
        }
        if exact.is_empty() { part } else { exact }
    });
    match found.len() {
        1 => Ok(found[0].0),
        0 => Err(format!("no installed or owned app matches '{s}' (try store_search for games you don't own)")),
        _ => Err(format!(
            "'{s}' matches several apps in your library: {}. Pass the app id.",
            found.iter().take(10).map(|(i, n)| format!("{n} ({i})")).collect::<Vec<_>>().join(", ")
        )),
    }
}

pub fn installed(root: &Path, appid: u32) -> Option<InstalledApp> {
    steam::installed_apps(root).into_iter().find(|a| a.appid == appid)
}

// ---------------------------------------------------------------- status

pub fn steam_running() -> Option<u32> {
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);
    if let Some(pid) = steam::steam_client_pid() {
        if let Some(p) = sys.process(sysinfo::Pid::from_u32(pid)) {
            if p.name().to_string_lossy().to_lowercase().starts_with("steam") {
                return Some(pid);
            }
        }
    }
    sys.processes()
        .values()
        .find(|p| {
            let n = p.name().to_string_lossy().to_lowercase();
            // Linux: "steam.exe" is Proton's per-game shim, not the client
            if cfg!(windows) { n == "steam.exe" } else { n == "steam" }
        })
        .map(|p| p.pid().as_u32())
}

pub fn status() -> Res<Value> {
    let root = steam::steam_root()?;
    let pid = steam_running();
    let libs = steam::libraries(&root);
    let installed = steam::installed_apps(&root);
    let accounts = steam::accounts(&root);
    let signed_in = accounts.iter().find(|a| a["signed_in_now"] == json!(true)).cloned();
    let running = steam::running_appid();
    let running_name = running.and_then(|id| {
        installed.iter().find(|a| a.appid == id).map(|a| a.name.clone()).or_else(|| steam::app_name_from_info(steam::appinfo(&root, id).as_ref()))
    });
    Ok(json!({
        "steam_path": root,
        "client_running": pid.is_some(),
        "client_pid": pid,
        "signed_in_account": signed_in,
        "note": if signed_in.is_none() { Some("No account is signed in to the running Steam client. Run client_action action=start and sign in once in the Steam window; ludora never handles passwords.") } else { None },
        "known_accounts": accounts.len(),
        "running_game": running.map(|id| json!({"appid": id, "name": running_name})),
        "libraries": libs.iter().map(|l| {
            let free = disk_free(&l.path);
            json!({"path": l.path, "label": l.label, "apps": l.app_sizes.len(), "free_space": free.map(steam::human_size)})
        }).collect::<Vec<_>>(),
        "installed_apps": installed.len(),
        "ludora_data_folder": files::data_dir(),
    }))
}

fn disk_free(p: &Path) -> Option<u64> {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let ps = p.to_string_lossy().to_lowercase();
    disks
        .list()
        .iter()
        .filter(|d| ps.starts_with(&d.mount_point().to_string_lossy().to_lowercase()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| d.available_space())
}

// ---------------------------------------------------------------- lists

pub fn list_installed(include_tools: bool, filter: Option<&str>) -> Res<Value> {
    let root = steam::steam_root()?;
    let apps = steam::installed_apps(&root);
    let mut out = Vec::new();
    steam::with_appinfo(&root, |m| {
        for a in &apps {
            let info = m.get(&a.appid);
            let ty = steam::app_type(info).unwrap_or_else(|| guess_type(&a.name));
            if !include_tools && ty != "game" && ty != "demo" && ty != "mod" {
                continue;
            }
            if let Some(f) = filter {
                if !a.name.to_lowercase().contains(&f.to_lowercase()) && a.appid.to_string() != f {
                    continue;
                }
            }
            let mut s = a.summary();
            s["type"] = json!(ty);
            out.push(s);
        }
    });
    Ok(json!({"count": out.len(), "include_tools": include_tools, "apps": out}))
}

fn guess_type(name: &str) -> String {
    let n = name.to_lowercase();
    if n.contains("redistributable") || n.contains("proton") || n.contains("runtime") || n.contains("dedicated server") || n.contains("sdk") {
        "tool".into()
    } else {
        "game".into()
    }
}

pub fn list_library(filter: Option<&str>, sort: &str, limit: usize) -> Res<Value> {
    let root = steam::steam_root()?;
    let acc = steam::current_account(&root).ok_or("no Steam account found on this PC")?;
    let local = steam::localconfig_apps(&root, acc);
    let installed: std::collections::HashMap<u32, InstalledApp> = steam::installed_apps(&root).into_iter().map(|a| (a.appid, a)).collect();
    let cfg = crate::config::load();
    let mut source = "local_cache";
    let mut web: Option<Vec<Value>> = None;
    if let Some(key) = cfg["webapi_key"].as_str().filter(|k| !k.is_empty()) {
        let sid = acc as u64 + steam::STEAMID64_BASE;
        match crate::store::owned_games(key, sid) {
            Ok(v) => {
                web = Some(v);
                source = "steam_web_api";
            }
            Err(e) => eprintln!("web api failed, using local cache: {e}"),
        }
    }
    let mut ids: Vec<u32> = match &web {
        Some(v) => v.iter().filter_map(|g| g["appid"].as_u64().map(|x| x as u32)).collect(),
        None => steam::library_cache_appids(&root, acc),
    };
    for id in installed.keys() {
        if !ids.contains(id) {
            ids.push(*id);
        }
    }
    let mut rows = Vec::new();
    steam::with_appinfo(&root, |m| {
        for id in &ids {
            let info = m.get(id);
            let ty = steam::app_type(info);
            if matches!(ty.as_deref(), Some("config") | Some("dlc") | Some("music") | Some("video") | Some("beta")) {
                continue;
            }
            let web_row = web.as_ref().and_then(|w| w.iter().find(|g| g["appid"].as_u64() == Some(*id as u64)));
            let name = web_row
                .and_then(|g| g["name"].as_str().map(|s| s.to_string()))
                .or_else(|| steam::app_name_from_info(info))
                .or_else(|| installed.get(id).map(|a| a.name.clone()))
                .unwrap_or_else(|| format!("App {id}"));
            if let Some(f) = filter {
                if !name.to_lowercase().contains(&f.to_lowercase()) {
                    continue;
                }
            }
            let lc = local.get(id);
            let playtime_min = web_row.and_then(|g| g["playtime_forever"].as_u64()).or_else(|| lc.and_then(|l| l.u64("Playtime"))).unwrap_or(0);
            let last_played = lc.and_then(|l| l.u64("LastPlayed")).filter(|&t| t > 0);
            rows.push(json!({
                "appid": id,
                "name": name,
                "type": ty,
                "installed": installed.contains_key(id),
                "playtime_hours": (playtime_min as f64 / 6.0).round() / 10.0,
                "last_played": last_played.map(steam::fmt_unix),
                "_lp": last_played.unwrap_or(0),
                "_pt": playtime_min,
            }));
        }
    });
    match sort {
        "playtime" => rows.sort_by(|a, b| b["_pt"].as_u64().cmp(&a["_pt"].as_u64())),
        "recent" => rows.sort_by(|a, b| b["_lp"].as_u64().cmp(&a["_lp"].as_u64())),
        _ => rows.sort_by(|a, b| a["name"].as_str().unwrap_or("").to_lowercase().cmp(&b["name"].as_str().unwrap_or("").to_lowercase())),
    }
    let total = rows.len();
    for r in rows.iter_mut() {
        r.as_object_mut().unwrap().remove("_lp");
        r.as_object_mut().unwrap().remove("_pt");
    }
    rows.truncate(limit);
    Ok(json!({
        "account_id": acc,
        "source": source,
        "source_note": if source == "local_cache" { "Apps the Steam client has cached for this account (owned + family shared seen in the library). Set a Steam Web API key with config_set for the exact owned list." } else { "Owned games from the Steam Web API." },
        "total": total,
        "returned": rows.len(),
        "apps": rows,
    }))
}

// ---------------------------------------------------------------- game info

pub fn launch_configs(info: Option<&Value>) -> Vec<Value> {
    let mut out = Vec::new();
    let Some(launch) = info.and_then(|i| i.pointer("/config/launch")).and_then(|l| l.as_object()) else { return out };
    for (idx, l) in launch {
        let os = l.pointer("/config/oslist").and_then(|v| v.as_str()).unwrap_or("");
        out.push(json!({
            "index": idx,
            "executable": l["executable"],
            "arguments": l["arguments"],
            "working_dir": l["workingdir"],
            "description": l["description"],
            "type": l["type"],
            "oslist": if os.is_empty() { Value::Null } else { json!(os) },
            "osarch": l.pointer("/config/osarch"),
            "beta_key": l.pointer("/config/betakey"),
        }));
    }
    out
}

fn os_ok(cfg: &Value) -> bool {
    let os = cfg["oslist"].as_str().unwrap_or("");
    let me = if cfg!(windows) { "windows" } else if cfg!(target_os = "macos") { "macos" } else { "linux" };
    os.is_empty() || os.split(',').any(|o| o.trim() == me)
}

pub fn game_info(root: &Path, appid: u32) -> Res<Value> {
    let info = steam::appinfo(root, appid);
    let inst = installed(root, appid);
    let acc = steam::current_account(root);
    let lc = acc.and_then(|a| steam::localconfig_apps(root, a).remove(&appid));
    let name = inst.as_ref().map(|a| a.name.clone()).or_else(|| steam::app_name_from_info(info.as_ref()));
    if name.is_none() && info.is_none() {
        return Err(format!("app {appid} is unknown to this Steam client (not installed, not in the appinfo cache). Try store_details."));
    }
    let common = info.as_ref().and_then(|i| i.get("common"));
    let ext = info.as_ref().and_then(|i| i.get("extended"));
    let assoc = |kind: &str| -> Vec<String> {
        common
            .and_then(|c| c.get("associations"))
            .and_then(|a| a.as_object())
            .map(|m| m.values().filter(|v| v["type"] == kind).filter_map(|v| v["name"].as_str().map(|s| s.to_string())).collect())
            .unwrap_or_default()
    };
    let mut devs = assoc("developer");
    if devs.is_empty() {
        if let Some(d) = ext.and_then(|e| e["developer"].as_str()) {
            devs.push(d.to_string());
        }
    }
    let mut pubs = assoc("publisher");
    if pubs.is_empty() {
        if let Some(d) = ext.and_then(|e| e["publisher"].as_str()) {
            pubs.push(d.to_string());
        }
    }
    let launches = launch_configs(info.as_ref());
    let install_path = inst.as_ref().map(|a| a.install_path());
    let dlc: Vec<u32> = ext
        .and_then(|e| e["listofdlc"].as_str())
        .map(|s| s.split(',').filter_map(|x| x.trim().parse().ok()).collect())
        .unwrap_or_default();
    let procs = install_path.as_ref().map(|p| game_processes(p, Some(appid))).unwrap_or_default();
    Ok(json!({
        "appid": appid,
        "name": name,
        "type": steam::app_type(info.as_ref()),
        "developers": devs,
        "publishers": pubs,
        "release_date": common.and_then(|c| c["steam_release_date"].as_u64()).map(steam::fmt_unix),
        "oslist": common.and_then(|c| c["oslist"].as_str()),
        "controller_support": common.and_then(|c| c["controller_support"].as_str()),
        "metacritic": common.and_then(|c| c["metacritic_score"].as_u64()),
        "installed": inst.as_ref().map(|a| a.summary()),
        "launch_configs": launches,
        "user_launch_options": lc.as_ref().and_then(|l| l.str("LaunchOptions")),
        "playtime_hours": lc.as_ref().and_then(|l| l.u64("Playtime")).map(|m| (m as f64 / 6.0).round() / 10.0),
        "last_played": lc.as_ref().and_then(|l| l.u64("LastPlayed")).filter(|&t| t > 0).map(steam::fmt_unix),
        "achievements": acc.and_then(|a| steam::library_cache_achievements(root, a, appid)),
        "running_processes": procs,
        "steam_reports_running": steam::app_reg_flags(appid)["running"],
        "engine": install_path.as_ref().map(|p| engine::detect(p)),
        "workshop": workshop_summary(root, appid),
        "folders": {
            "install": install_path,
            "workshop_content": files::root_dir(Some(appid), "workshop").ok(),
            "cloud_saves": acc.map(|a| steam::userdata_dir(root, a).join(appid.to_string()).join("remote")).filter(|p| p.exists()),
        },
        "dlc_count": dlc.len(),
        "store_url": format!("https://store.steampowered.com/app/{appid}/"),
        "has_workshop": common.and_then(|c| c["workshop_visible"].as_str()).map(|s| s == "1"),
        "modding_hint": "call mod_guide for the full modding guide (engine cross-checked online, tools, community hubs, next steps)",
    }))
}

// ---------------------------------------------------------------- processes

/// Processes of a game: executables under its folder, plus (Linux/Proton) the Windows processes
/// started for it. Wine processes run from a Proton binary, so their exe is not under the
/// install folder: they are found by the install path in their command line (any drive letter,
/// e.g. `S:\\steamapps\\common\\Game\\game.exe`) or by `SteamAppId=<appid>` in their environment
/// (launchers that live elsewhere in the prefix, like the Rockstar Games Launcher).
pub fn game_processes(install: &Path, appid: Option<u32>) -> Vec<Value> {
    let mut sys = System::new();
    refresh_full(&mut sys);
    let mut out = Vec::new();
    for p in sys.processes().values() {
        if let Some(why) = proc_match(p, install, appid) {
            out.push(json!({
                "pid": p.pid().as_u32(),
                "name": p.name().to_string_lossy(),
                "exe": p.exe(),
                "matched_by": why,
                "memory_mb": p.memory() / 1024 / 1024,
                "running_seconds": p.run_time(),
            }));
        }
    }
    out
}

/// exe + command line + environment (a plain refresh skips cmd/environ, which Proton matching needs)
fn refresh_full(sys: &mut System) {
    use sysinfo::{ProcessRefreshKind, UpdateKind};
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_memory().with_exe(UpdateKind::Always).with_cmd(UpdateKind::Always).with_environ(UpdateKind::Always),
    );
}

pub fn debug_procs() {
    let mut sys = System::new();
    refresh_full(&mut sys);
    for p in sys.processes().values() {
        let name = p.name().to_string_lossy().to_string();
        let first = p.cmd().first().map(|a| a.to_string_lossy().to_string()).unwrap_or_default();
        if name.to_lowercase().contains(".exe") || first.to_lowercase().contains(".exe") {
            let env = p.environ().iter().map(|e| e.to_string_lossy().to_string()).filter(|e| e.to_lowercase().starts_with("steamappid")).collect::<Vec<_>>();
            println!("{} name={name:?} cmd0={first:?} ncmd={} nenv={} {env:?}", p.pid(), p.cmd().len(), p.environ().len());
        }
    }
}

fn proc_match(p: &sysinfo::Process, install: &Path, appid: Option<u32>) -> Option<&'static str> {
    if p.thread_kind().is_some() {
        return None; // Linux lists every thread as a task: keep processes only
    }
    let base = install.to_string_lossy().to_lowercase();
    if p.exe().map(|e| e.to_string_lossy().to_lowercase().starts_with(&base)).unwrap_or(false) {
        return Some("exe");
    }
    if cfg!(windows) {
        return None;
    }
    // Linux: only Windows (.exe) processes; never Steam's own helpers, Python or shell wrappers
    let name = p.name().to_string_lossy().to_lowercase();
    let first = p.cmd().first().map(|a| a.to_string_lossy().to_lowercase().replace('\\', "/")).unwrap_or_default();
    if !name.ends_with(".exe") && !first.ends_with(".exe") {
        return None;
    }
    // "<library>/steamapps/common/<folder>" -> "/steamapps/common/<folder>/"; instances use their last 2 parts
    let norm = base.replace('\\', "/");
    let tail = match norm.find("/steamapps/") {
        Some(i) => norm[i..].to_string(),
        None => {
            let parts: Vec<&str> = norm.trim_end_matches('/').rsplitn(3, '/').collect();
            format!("/{}/{}", parts.get(1).unwrap_or(&""), parts.first().unwrap_or(&""))
        }
    };
    let tail = format!("{}/", tail.trim_end_matches('/'));
    if first.contains(&tail) {
        return Some("cmdline");
    }
    if let Some(id) = appid {
        let want = format!("steamappid={id}");
        if p.environ().iter().any(|e| e.to_string_lossy().to_lowercase() == want) {
            return Some("steam_app_env");
        }
    }
    None
}

/// Terminate every process of the game (see game_processes).
pub fn kill_under(dir: &Path, appid: Option<u32>) -> Vec<Value> {
    let mut sys = System::new();
    refresh_full(&mut sys);
    let mut killed = Vec::new();
    for p in sys.processes().values() {
        if proc_match(p, dir, appid).is_some() && p.kill() {
            killed.push(json!({"pid": p.pid().as_u32(), "name": p.name().to_string_lossy()}));
        }
    }
    killed
}

pub fn stop_game(root: &Path, appid: u32) -> Res<Value> {
    let inst = installed(root, appid).ok_or(format!("app {appid} is not installed"))?;
    let killed = kill_under(&inst.install_path(), Some(appid));
    Ok(json!({"appid": appid, "killed": killed, "note": if killed.is_empty() { "no running process found inside the install folder" } else { "processes terminated" }}))
}

// ---------------------------------------------------------------- launching

pub struct LaunchReq {
    pub appid: u32,
    pub args: Vec<String>,
    pub mode: String,
    pub config_index: Option<String>,
    pub wait_seconds: u64,
    pub dry_run: bool,
    /// run from this folder instead of the real install (test instances); forces direct mode
    pub base: Option<PathBuf>,
}

/// Counter-Strike 2 mod testing always goes through the Ludora mod menu: start it (it replaces
/// any running copy and exits by itself when the game closes).
pub fn start_cs2_menu() -> Option<bool> {
    let menu = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("ludora-menu.exe"))).filter(|p| p.is_file())?;
    let mut c = Command::new(menu);
    c.arg("--with-game").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    c.creation_flags(DETACHED);
    no_inherit_stdio();
    Some(c.spawn().is_ok())
}

/// Direct launch of the game's own executable from another folder (a test instance).
pub fn launch_in(root: &Path, appid: u32, dir: &Path, args: Vec<String>, config_index: Option<String>, wait_seconds: u64, dry_run: bool) -> Res<Value> {
    launch(root, LaunchReq { appid, args, mode: "direct".into(), config_index, wait_seconds, dry_run, base: Some(dir.to_path_buf()) })
}

pub fn launch(root: &Path, req: LaunchReq) -> Res<Value> {
    let inst = installed(root, req.appid);
    let info = steam::appinfo(root, req.appid);
    let name = inst.as_ref().map(|a| a.name.clone()).or_else(|| steam::app_name_from_info(info.as_ref()));
    let Some(inst) = inst else {
        return Err(format!("{} ({}) is not installed. Use client_action with action=install first.", name.unwrap_or_default(), req.appid));
    };
    let install = req.base.clone().unwrap_or_else(|| inst.install_path());
    let mode = if req.base.is_some() { "direct".to_string() } else { req.mode.clone() };
    let mut cmd_desc: Vec<String>;
    let mut log_file: Option<PathBuf> = None;
    let child_pid: Option<u32>;

    match mode.as_str() {
        "direct" => {
            let cfgs: Vec<Value> = launch_configs(info.as_ref()).into_iter().filter(os_ok).collect();
            let cfg = match &req.config_index {
                Some(i) => cfgs.iter().find(|c| c["index"].as_str() == Some(i.as_str())).cloned(),
                None => {
                    // main entry: explicit "default", else no description (not "Play previous build"...),
                    // preferring a 64-bit build
                    let main: Vec<&Value> = {
                        let d: Vec<&Value> = cfgs.iter().filter(|c| c["type"].as_str() == Some("default")).collect();
                        if !d.is_empty() { d } else { cfgs.iter().filter(|c| c["description"].is_null()).collect() }
                    };
                    let arch = |c: &&Value| c["osarch"].as_str().map(|s| s.to_string()).or_else(|| c["osarch"].as_u64().map(|n| n.to_string()));
                    main.iter().find(|c| arch(c).as_deref() == Some("64")).or_else(|| main.first()).map(|c| (*c).clone()).or_else(|| cfgs.first().cloned())
                }
            }
            .ok_or("no launch configuration for this OS in appinfo; use mode=steam")?;
            let exe_rel = cfg["executable"].as_str().unwrap_or_default().replace('\\', "/");
            let exe = files::resolve(&install, &exe_rel)?;
            let wd = match cfg["working_dir"].as_str().filter(|s| !s.is_empty()) {
                Some(w) => files::resolve(&install, &w.replace('\\', "/"))?,
                None => exe.parent().map(|p| p.to_path_buf()).unwrap_or(install.clone()),
            };
            let mut args: Vec<String> = cfg["arguments"].as_str().map(split_args).unwrap_or_default();
            args.extend(req.args.iter().cloned());
            cmd_desc = std::iter::once(exe.to_string_lossy().to_string()).chain(args.iter().cloned()).collect();
            if req.dry_run {
                return Ok(json!({"dry_run": true, "mode": "direct", "command": cmd_desc, "working_dir": wd, "env": {"SteamAppId": req.appid, "SteamGameId": req.appid}}));
            }
            let logs = files::data_dir().join("logs");
            std::fs::create_dir_all(&logs).map_err(|e| e.to_string())?;
            let lf = logs.join(format!("{}-{}.log", req.appid, steam::now_unix()));
            let out = std::fs::File::create(&lf).map_err(|e| e.to_string())?;
            let err = out.try_clone().map_err(|e| e.to_string())?;
            let mut c = Command::new(&exe);
            c.args(&args).current_dir(&wd).env("SteamAppId", req.appid.to_string()).env("SteamGameId", req.appid.to_string()).stdin(Stdio::null()).stdout(out).stderr(err);
            #[cfg(windows)]
            c.creation_flags(DETACHED);
            no_inherit_stdio();
            let child = c.spawn().map_err(|e| format!("failed to start {}: {e}", exe.display()))?;
            child_pid = Some(child.id());
            log_file = Some(lf);
        }
        _ => {
            let exe = steam::steam_exe(root);
            let mut args = vec!["-applaunch".to_string(), req.appid.to_string()];
            args.extend(req.args.iter().cloned());
            cmd_desc = std::iter::once(exe.to_string_lossy().to_string()).chain(args.iter().cloned()).collect();
            if req.dry_run {
                return Ok(json!({"dry_run": true, "mode": "steam", "command": cmd_desc}));
            }
            spawn_detached(&exe, &args)?;
            child_pid = None;
            if !req.args.is_empty() {
                cmd_desc.push("(Steam may show a one-time dialog asking the user to allow launch arguments)".into());
            }
        }
    }

    // optionally wait until a process appears inside the install folder
    let mut procs = Vec::new();
    let t0 = std::time::Instant::now();
    while req.wait_seconds > 0 && t0.elapsed().as_secs() < req.wait_seconds {
        procs = game_processes(&install, Some(req.appid));
        if !procs.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(700));
    }
    // CS2 started for mod testing (tools mode): the Ludora mod menu comes with it
    let menu = if req.appid == 730 && req.args.iter().any(|a| a.eq_ignore_ascii_case("-tools")) { start_cs2_menu() } else { None };
    Ok(json!({
        "mod_menu_started": menu,
        "launched": true,
        "appid": req.appid,
        "name": name,
        "mode": mode,
        "instance_folder": req.base,
        "command": cmd_desc,
        "pid": child_pid,
        "log_file": log_file,
        "processes": procs,
        "waited_seconds": t0.elapsed().as_secs(),
        "hint": if req.wait_seconds > 0 && procs.is_empty() { Some("no game process seen yet; it may still be starting or updating. Check with game_status.") } else { None },
    }))
}

fn split_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut q = false;
    for c in s.chars() {
        match c {
            '"' => q = !q,
            ' ' | '\t' if !q => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Children must not inherit this process's stdio handles (a pipe to the MCP client or a shell):
/// otherwise the reader never sees EOF while the game runs.
#[cfg(windows)]
fn no_inherit_stdio() {
    use windows_sys::Win32::Foundation::{SetHandleInformation, HANDLE_FLAG_INHERIT};
    use windows_sys::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE};
    unsafe {
        for h in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            let handle = GetStdHandle(h);
            if !handle.is_null() {
                SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0);
            }
        }
    }
}
#[cfg(not(windows))]
fn no_inherit_stdio() {}

fn spawn_detached(exe: &Path, args: &[String]) -> Res<()> {
    no_inherit_stdio();
    let mut c = Command::new(exe);
    c.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    c.creation_flags(DETACHED);
    c.spawn().map(|_| ()).map_err(|e| format!("failed to run {}: {e}", exe.display()))
}

// ---------------------------------------------------------------- Steam client actions

pub fn steam_action(root: &Path, action: &str, appid: Option<u32>, dry_run: bool) -> Res<Value> {
    let need = || appid.ok_or(format!("action '{action}' needs an app"));
    let uri = match action {
        "install" => format!("steam://install/{}", need()?),
        "validate" | "verify" => format!("steam://validate/{}", need()?),
        "store_page" => format!("steam://store/{}", need()?),
        "library_page" => format!("steam://nav/games/details/{}", need()?),
        "workshop_page" => format!("steam://url/SteamWorkshopPage/{}", need()?),
        "properties" => format!("steam://gameproperties/{}", need()?),
        "backup" => format!("steam://backup/{}", need()?),
        "downloads" => "steam://open/downloads".into(),
        "library" => "steam://open/games".into(),
        // Games-only scope: no friends, chat, profile, support, market, wallet or
        // client settings. Only the game-related URIs above are reachable.
        "start" => return steam_start(root, true, dry_run),
        "start_visible" => return steam_start(root, false, dry_run),
        "shutdown" => {
            let exe = steam::steam_exe(root);
            if !dry_run {
                spawn_detached(&exe, &["-shutdown".into()])?;
            }
            return Ok(json!({"action": "shutdown", "dry_run": dry_run, "note": "Steam is closing; running games keep running but lose Steam features."}));
        }
        other => return Err(format!("unknown or out-of-scope action '{other}'. Ludora only covers games and never removes them: install, validate, store_page, library_page, workshop_page, properties, backup, downloads, library, start, start_visible, shutdown")),
    };
    let exe = steam::steam_exe(root);
    if !dry_run {
        spawn_detached(&exe, &[uri.clone()])?;
    }
    Ok(json!({
        "action": action,
        "uri": uri,
        "dry_run": dry_run,
        "note": match action {
            "install" => "Steam opens a confirmation dialog: the user (or a GUI agent) must confirm it. Poll game_status / list_installed to follow progress.",
            "validate" | "verify" => "Steam re-checks all files and restores modified/missing ones. This UNDOES manual mods in the install folder.",
            _ => "Opened in the Steam client.",
        }
    }))
}

pub fn steam_start(root: &Path, silent: bool, dry_run: bool) -> Res<Value> {
    if let Some(pid) = steam_running() {
        return Ok(json!({"already_running": true, "pid": pid}));
    }
    let exe = steam::steam_exe(root);
    let args: Vec<String> = if silent { vec!["-silent".into()] } else { vec![] };
    if !dry_run {
        spawn_detached(&exe, &args)?;
    }
    Ok(json!({"started": !dry_run, "silent": silent, "note": "Steam signs in with the saved login (Remember me). If no login is saved, the user must sign in once in the Steam window; ludora never asks for or stores passwords."}))
}

pub fn game_status(root: &Path, appid: u32) -> Res<Value> {
    let inst = installed(root, appid);
    let reg = steam::app_reg_flags(appid);
    let procs = inst.as_ref().map(|a| game_processes(&a.install_path(), Some(appid))).unwrap_or_default();
    let m = inst.as_ref().map(|a| a.manifest.clone());
    let progress = m.as_ref().and_then(|m| {
        let to = m.u64("BytesToDownload").unwrap_or(0);
        let done = m.u64("BytesDownloaded").unwrap_or(0);
        if to > 0 && done < to { Some(json!({"downloaded": steam::human_size(done), "total": steam::human_size(to), "percent": (done as f64 * 1000.0 / to as f64).round() / 10.0})) } else { None }
    });
    Ok(json!({
        "appid": appid,
        "name": inst.as_ref().map(|a| a.name.clone()).or_else(|| steam::app_name_from_info(steam::appinfo(root, appid).as_ref())),
        "installed": inst.is_some(),
        "state": inst.as_ref().map(|a| steam::decode_state(a.state_flags())),
        "download_progress": progress,
        "steam_registry": reg,
        "running": !procs.is_empty() || reg["running"] == json!(true),
        "processes": procs,
    }))
}

// ---------------------------------------------------------------- workshop

pub fn workshop_summary(root: &Path, appid: u32) -> Option<Value> {
    for lib in steam::libraries(root) {
        let acf = lib.path.join("steamapps").join("workshop").join(format!("appworkshop_{appid}.acf"));
        if let Some(kv) = vdf::parse_file(&acf) {
            let n = kv.path(&["AppWorkshop", "WorkshopItemsInstalled"]).map(|w| w.entries().len()).unwrap_or(0);
            let size = kv.path(&["AppWorkshop", "SizeOnDisk"]).and_then(|v| v.as_str()).and_then(|s| s.parse().ok()).unwrap_or(0);
            return Some(json!({"items_installed": n, "size": steam::human_size(size)}));
        }
    }
    None
}

pub fn workshop_items(root: &Path, appid: u32, with_titles: bool, filter: Option<&str>, limit: usize) -> Res<Value> {
    let mut items = Vec::new();
    for lib in steam::libraries(root) {
        let wdir = lib.path.join("steamapps").join("workshop");
        let Some(kv) = vdf::parse_file(&wdir.join(format!("appworkshop_{appid}.acf"))) else { continue };
        let details = kv.path(&["AppWorkshop", "WorkshopItemDetails"]);
        if let Some(inst) = kv.path(&["AppWorkshop", "WorkshopItemsInstalled"]) {
            for (id, it) in inst.entries() {
                let folder = wdir.join("content").join(appid.to_string()).join(id);
                let files: Vec<String> = std::fs::read_dir(&folder)
                    .map(|rd| rd.flatten().take(20).map(|e| e.file_name().to_string_lossy().to_string()).collect())
                    .unwrap_or_default();
                let d = details.and_then(|d| d.get(id));
                items.push(json!({
                    "id": id,
                    "size": it.u64("size").map(steam::human_size),
                    "updated": it.u64("timeupdated").map(steam::fmt_unix),
                    "subscribed": d.and_then(|d| d.str("subscribedby")).map(|s| s != "0"),
                    "folder": folder,
                    "files": files,
                    "url": format!("https://steamcommunity.com/sharedfiles/filedetails/?id={id}"),
                }));
            }
        }
    }
    if with_titles && !items.is_empty() {
        let ids: Vec<String> = items.iter().filter_map(|i| i["id"].as_str().map(|s| s.to_string())).collect();
        if let Ok(titles) = crate::store::workshop_titles(&ids) {
            for it in items.iter_mut() {
                if let Some(t) = titles.get(it["id"].as_str().unwrap_or("")) {
                    it["title"] = json!(t);
                }
            }
        }
    }
    if let Some(f) = filter.filter(|f| !f.is_empty()) {
        let f = f.to_lowercase();
        items.retain(|i| i["id"].as_str() == Some(f.as_str()) || i["title"].as_str().map(|t| t.to_lowercase().contains(&f)).unwrap_or(false));
    }
    let total = items.len();
    items.truncate(limit);
    Ok(json!({"appid": appid, "count": total, "returned": items.len(), "items": items,
              "hint": "Garry's Mod .gma files can be listed/extracted with vpk_list / vpk_extract (absolute path)"}))
}

// ---------------------------------------------------------------- launch options

pub fn set_launch_options(root: &Path, appid: u32, options: &str) -> Res<Value> {
    if steam_running().is_some() {
        return Err("Steam is running and would overwrite this change on exit. Close Steam first (client_action action=shutdown), then retry; or pass the arguments to launch_game instead.".into());
    }
    let acc = steam::current_account(root).ok_or("no Steam account found")?;
    let f = steam::userdata_dir(root, acc).join("config").join("localconfig.vdf");
    let text = std::fs::read_to_string(&f).map_err(|e| e.to_string())?;
    let bak = files::data_dir().join("backups").join(format!("localconfig-{}.vdf", steam::now_unix()));
    std::fs::create_dir_all(bak.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&bak, &text).map_err(|e| e.to_string())?;
    let mut kv = vdf::parse(&text);
    let path = ["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"];
    let apps = get_or_create(&mut kv, &path);
    let app = get_or_create_one(apps, &appid.to_string());
    if let vdf::Kv::Map(items) = app {
        items.retain(|(k, _)| !k.eq_ignore_ascii_case("LaunchOptions"));
        items.push(("LaunchOptions".into(), vdf::Kv::Str(options.into())));
    }
    std::fs::write(&f, vdf::write(&kv)).map_err(|e| e.to_string())?;
    Ok(json!({"appid": appid, "launch_options": options, "backup": bak}))
}

fn get_or_create<'a>(kv: &'a mut vdf::Kv, path: &[&str]) -> &'a mut vdf::Kv {
    let mut cur = kv;
    for k in path {
        cur = get_or_create_one(cur, k);
    }
    cur
}

fn get_or_create_one<'a>(kv: &'a mut vdf::Kv, key: &str) -> &'a mut vdf::Kv {
    if let vdf::Kv::Str(_) = kv {
        *kv = vdf::Kv::Map(Vec::new());
    }
    let vdf::Kv::Map(items) = kv else { unreachable!() };
    let pos = items.iter().position(|(k, _)| k.eq_ignore_ascii_case(key));
    let i = match pos {
        Some(i) => i,
        None => {
            items.push((key.to_string(), vdf::Kv::Map(Vec::new())));
            items.len() - 1
        }
    };
    &mut items[i].1
}
