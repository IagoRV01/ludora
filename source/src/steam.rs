//! Reads the state of the locally installed Steam client: install path, libraries,
//! installed app manifests, logged-in accounts, per-user config and the appinfo cache.
//! Everything here is read-only; actions live in `actions.rs`.

use crate::vdf::{self, BinReader, Kv};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

pub const STEAMID64_BASE: u64 = 76561197960265728;

pub type Res<T> = Result<T, String>;

pub fn steam_root() -> Res<PathBuf> {
    if let Ok(p) = std::env::var("LUDORA_STEAM_PATH") {
        let p = PathBuf::from(p);
        if p.join("steamapps").is_dir() {
            return Ok(p);
        }
    }
    #[cfg(windows)]
    {
        use winreg::enums::*;
        use winreg::RegKey;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if let Ok(k) = hkcu.open_subkey("Software\\Valve\\Steam") {
            if let Ok(p) = k.get_value::<String, _>("SteamPath") {
                let p = PathBuf::from(p.replace('/', "\\"));
                if p.join("steamapps").is_dir() {
                    return Ok(p);
                }
            }
        }
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        for sub in ["SOFTWARE\\WOW6432Node\\Valve\\Steam", "SOFTWARE\\Valve\\Steam"] {
            if let Ok(k) = hklm.open_subkey(sub) {
                if let Ok(p) = k.get_value::<String, _>("InstallPath") {
                    let p = PathBuf::from(p);
                    if p.join("steamapps").is_dir() {
                        return Ok(p);
                    }
                }
            }
        }
        for p in ["C:\\Program Files (x86)\\Steam", "C:\\Program Files\\Steam"] {
            let p = PathBuf::from(p);
            if p.join("steamapps").is_dir() {
                return Ok(p);
            }
        }
    }
    #[cfg(not(windows))]
    {
        if let Some(home) = std::env::var_os("HOME") {
            let home = PathBuf::from(home);
            for rel in [
                ".steam/steam",
                ".local/share/Steam",
                ".var/app/com.valvesoftware.Steam/.local/share/Steam",
                "Library/Application Support/Steam",
            ] {
                let p = home.join(rel);
                if p.join("steamapps").is_dir() {
                    return Ok(p.canonicalize().unwrap_or(p));
                }
            }
        }
    }
    Err("Steam installation not found (set LUDORA_STEAM_PATH)".into())
}

pub fn steam_exe(root: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        root.join("steam.exe")
    }
    #[cfg(not(windows))]
    {
        let _ = root;
        PathBuf::from("steam")
    }
}

// ---------------------------------------------------------------- registry

#[cfg(windows)]
fn reg_dword(sub: &str, name: &str) -> Option<u32> {
    use winreg::enums::*;
    use winreg::RegKey;
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(sub)
        .ok()?
        .get_value::<u32, _>(name)
        .ok()
}
/// Linux/macOS: the client keeps its "registry" in ~/.steam/registry.vdf
/// (Registry/HKCU/Software/Valve/Steam/..., values as decimal or 0x hex strings).
#[cfg(not(windows))]
fn reg_dword(sub: &str, name: &str) -> Option<u32> {
    let home = std::env::var_os("HOME")?;
    let kv = vdf::parse_file(&Path::new(&home).join(".steam").join("registry.vdf"))?;
    let mut node = kv.get("Registry")?.get("HKCU")?;
    for part in sub.split('\\') {
        node = node.get(part)?;
    }
    let v = node.str(name)?.trim().to_string();
    match v.strip_prefix("0x").or_else(|| v.strip_prefix("0X")) {
        Some(h) => u32::from_str_radix(h, 16).ok(),
        None => v.parse::<u64>().ok().map(|n| n as u32),
    }
}

/// Account id (32-bit) of the user currently signed in to the running client.
pub fn active_account_id() -> Option<u32> {
    reg_dword("Software\\Valve\\Steam\\ActiveProcess", "ActiveUser").filter(|&v| v != 0)
}
pub fn steam_client_pid() -> Option<u32> {
    reg_dword("Software\\Valve\\Steam\\ActiveProcess", "pid").filter(|&v| v != 0)
}
/// App id Steam itself reports as running (0 / None when nothing runs).
pub fn running_appid() -> Option<u32> {
    reg_dword("Software\\Valve\\Steam", "RunningAppID").filter(|&v| v != 0)
}
pub fn app_reg_flags(appid: u32) -> Value {
    let sub = format!("Software\\Valve\\Steam\\Apps\\{appid}");
    json!({
        "running": reg_dword(&sub, "Running").map(|v| v != 0),
        "updating": reg_dword(&sub, "Updating").map(|v| v != 0),
        "installed": reg_dword(&sub, "Installed").map(|v| v != 0),
    })
}

// ---------------------------------------------------------------- libraries

#[derive(Debug, Clone)]
pub struct Library {
    pub path: PathBuf,
    pub label: String,
    pub app_sizes: BTreeMap<u32, u64>,
}

pub fn libraries(root: &Path) -> Vec<Library> {
    let mut out = Vec::new();
    let file = root.join("steamapps").join("libraryfolders.vdf");
    if let Some(kv) = vdf::parse_file(&file) {
        if let Some(lf) = kv.get("libraryfolders") {
            for (_, lib) in lf.entries() {
                let path = match lib {
                    Kv::Str(s) => s.clone(), // very old format
                    Kv::Map(_) => lib.str("path").unwrap_or_default().to_string(),
                };
                if path.is_empty() {
                    continue;
                }
                let mut app_sizes = BTreeMap::new();
                if let Some(apps) = lib.get("apps") {
                    for (k, v) in apps.entries() {
                        if let Ok(id) = k.parse::<u32>() {
                            app_sizes.insert(id, v.as_str().and_then(|s| s.parse().ok()).unwrap_or(0));
                        }
                    }
                }
                out.push(Library {
                    path: PathBuf::from(path),
                    label: lib.str("label").unwrap_or_default().to_string(),
                    app_sizes,
                });
            }
        }
    }
    if out.is_empty() {
        out.push(Library { path: root.to_path_buf(), label: String::new(), app_sizes: BTreeMap::new() });
    }
    out
}

// ---------------------------------------------------------------- installed apps

#[derive(Debug, Clone)]
pub struct InstalledApp {
    pub appid: u32,
    pub name: String,
    pub installdir: String,
    pub library: PathBuf,
    pub manifest: Kv,
}

impl InstalledApp {
    pub fn install_path(&self) -> PathBuf {
        self.library.join("steamapps").join("common").join(&self.installdir)
    }
    pub fn state_flags(&self) -> u64 {
        self.manifest.u64("StateFlags").unwrap_or(0)
    }
    pub fn summary(&self) -> Value {
        let m = &self.manifest;
        let flags = self.state_flags();
        json!({
            "appid": self.appid,
            "name": self.name,
            "install_path": self.install_path(),
            "size_bytes": m.u64("SizeOnDisk").unwrap_or(0),
            "size": human_size(m.u64("SizeOnDisk").unwrap_or(0)),
            "buildid": m.str("buildid"),
            "last_updated": m.u64("LastUpdated").map(fmt_unix),
            "last_played": m.u64("LastPlayed").filter(|&t| t > 0).map(fmt_unix),
            "state": decode_state(flags),
            "ready_to_play": flags & 4 != 0 && flags & (2 | 32 | 128 | 1048576) == 0,
            "update_pending": flags & 2 != 0 || m.str("TargetBuildID").zip(m.str("buildid")).map(|(a, b)| a != b && a != "0").unwrap_or(false),
        })
    }
}

pub fn installed_apps(root: &Path) -> Vec<InstalledApp> {
    let mut out = Vec::new();
    for lib in libraries(root) {
        let dir = lib.path.join("steamapps");
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let fname = e.file_name().to_string_lossy().to_string();
            if !(fname.starts_with("appmanifest_") && fname.ends_with(".acf")) {
                continue;
            }
            let Some(kv) = vdf::parse_file(&e.path()) else { continue };
            let Some(st) = kv.get("AppState").cloned() else { continue };
            let Some(appid) = st.u64("appid").map(|v| v as u32) else { continue };
            out.push(InstalledApp {
                appid,
                name: st.str("name").unwrap_or_default().to_string(),
                installdir: st.str("installdir").unwrap_or_default().to_string(),
                library: lib.path.clone(),
                manifest: st,
            });
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

pub fn decode_state(flags: u64) -> Vec<&'static str> {
    const NAMES: &[(u64, &str)] = &[
        (1, "uninstalled"),
        (2, "update_required"),
        (4, "fully_installed"),
        (8, "encrypted"),
        (16, "locked"),
        (32, "files_missing"),
        (64, "app_running"),
        (128, "files_corrupt"),
        (256, "update_running"),
        (512, "update_paused"),
        (1024, "update_started"),
        (2048, "uninstalling"),
        (4096, "backup_running"),
        (65536, "reconfiguring"),
        (131072, "validating"),
        (262144, "adding_files"),
        (524288, "preallocating"),
        (1048576, "downloading"),
        (2097152, "staging"),
        (4194304, "committing"),
        (8388608, "update_stopping"),
    ];
    NAMES.iter().filter(|(b, _)| flags & b != 0).map(|(_, n)| *n).collect()
}

// ---------------------------------------------------------------- accounts

/// Linux: the client no longer writes ActiveProcess/ActiveUser to registry.vdf, so while it runs
/// (~/.steam/steam.pid alive) the MostRecent login of loginusers.vdf is the signed-in account.
fn client_alive_linux() -> bool {
    if cfg!(windows) {
        return false;
    }
    let Some(home) = std::env::var_os("HOME") else { return false };
    std::fs::read_to_string(Path::new(&home).join(".steam").join("steam.pid"))
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .map(|pid| Path::new(&format!("/proc/{pid}")).exists())
        .unwrap_or(false)
}

pub fn accounts(root: &Path) -> Vec<Value> {
    let mut active = active_account_id();
    let linux_guess = active.is_none() && client_alive_linux();
    let mut out = Vec::new();
    if let Some(kv) = vdf::parse_file(&root.join("config").join("loginusers.vdf")) {
        if let Some(users) = kv.get("users") {
            for (sid, u) in users.entries() {
                let Ok(id64) = sid.parse::<u64>() else { continue };
                let account_id = (id64.wrapping_sub(STEAMID64_BASE)) as u32;
                // Games-only scope: just enough to know whose library this is.
                // No login names, profile links or account settings are exposed.
                out.push(json!({
                    "steamid64": sid,
                    "account_id": account_id,
                    "persona_name": u.str("PersonaName"),
                    "signed_in_now": active == Some(account_id),
                    "last_login": u.u64("timestamp").map(fmt_unix),
                }));
            }
        }
    }
    // Linux, client running: the most recent login (MostRecent=1, else the newest timestamp)
    if linux_guess && !out.is_empty() {
        if let Some(kv) = vdf::parse_file(&root.join("config").join("loginusers.vdf")) {
            let users: Vec<(u32, bool, u64)> = kv.get("users").map(|us| us.entries().iter().filter_map(|(sid, u)| {
                let id = sid.parse::<u64>().ok()?.wrapping_sub(STEAMID64_BASE) as u32;
                Some((id, u.str("MostRecent") == Some("1"), u.u64("timestamp").unwrap_or(0)))
            }).collect()).unwrap_or_default();
            active = users.iter().find(|u| u.1).or_else(|| users.iter().max_by_key(|u| u.2)).map(|u| u.0);
        }
        for a in out.iter_mut() {
            a["signed_in_now"] = json!(a["account_id"].as_u64().map(|x| x as u32) == active);
        }
    }
    out
}

/// The account whose data we show: the signed-in one, else the most recent login.
pub fn current_account(root: &Path) -> Option<u32> {
    if let Some(a) = active_account_id() {
        return Some(a);
    }
    let accs = accounts(root);
    if let Some(a) = accs.iter().find(|a| a["signed_in_now"] == json!(true)).and_then(|a| a["account_id"].as_u64()) {
        return Some(a as u32);
    }
    accs.iter()
        .max_by_key(|a| a["last_login"].as_str().map(|s| s.to_string()))
        .and_then(|a| a["account_id"].as_u64())
        .map(|v| v as u32)
}

pub fn userdata_dir(root: &Path, account: u32) -> PathBuf {
    root.join("userdata").join(account.to_string())
}

/// Per-app entries of userdata/<acct>/config/localconfig.vdf (playtime, launch options).
pub fn localconfig_apps(root: &Path, account: u32) -> HashMap<u32, Kv> {
    let mut out = HashMap::new();
    let f = userdata_dir(root, account).join("config").join("localconfig.vdf");
    if let Some(kv) = vdf::parse_file(&f) {
        if let Some(apps) = kv.path(&["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"]) {
            for (k, v) in apps.entries() {
                if let Ok(id) = k.parse() {
                    out.insert(id, v.clone());
                }
            }
        }
    }
    out
}

/// App ids the Steam library UI has cached for this account (≈ owned + family shared).
pub fn library_cache_appids(root: &Path, account: u32) -> Vec<u32> {
    let dir = userdata_dir(root, account).join("config").join("librarycache");
    let mut ids: Vec<u32> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().to_string();
                    n.strip_suffix(".json").and_then(|s| s.parse().ok())
                })
                .collect()
        })
        .unwrap_or_default();
    ids.sort();
    ids
}

/// Achievement summary from the library cache json, if present.
pub fn library_cache_achievements(root: &Path, account: u32, appid: u32) -> Option<Value> {
    let f = userdata_dir(root, account).join("config").join("librarycache").join(format!("{appid}.json"));
    let v: Value = serde_json::from_slice(&std::fs::read(f).ok()?).ok()?;
    for item in v.as_array()? {
        let arr = item.as_array()?;
        if arr.first()?.as_str()? == "achievements" {
            let d = &arr.get(1)?["data"];
            return Some(json!({
                "achieved": d["nAchieved"],
                "total": d["nTotal"],
            }));
        }
    }
    None
}

// ---------------------------------------------------------------- appinfo.vdf

static APPINFO: Mutex<Option<(SystemTime, PathBuf, HashMap<u32, Value>)>> = Mutex::new(None);

fn load_appinfo(path: &Path) -> Res<HashMap<u32, Value>> {
    let data = std::fs::read(path).map_err(|e| format!("read appinfo.vdf: {e}"))?;
    let mut r = BinReader { d: &data, i: 0 };
    let magic = r.u32().ok_or("appinfo truncated")?;
    let _universe = r.u32();
    let version = magic & 0xff;
    if magic >> 8 != 0x075644 {
        return Err(format!("unknown appinfo magic {magic:#x}"));
    }
    let mut strings: Option<Vec<String>> = None;
    if version >= 0x29 {
        let off = r.u64().ok_or("appinfo truncated")? as usize;
        let mut sr = BinReader { d: &data, i: off };
        let n = sr.u32().ok_or("bad string table")?;
        let mut tab = Vec::with_capacity(n as usize);
        for _ in 0..n {
            tab.push(sr.cstr().ok_or("bad string table")?);
        }
        strings = Some(tab);
    }
    let mut out = HashMap::new();
    loop {
        let appid = match r.u32() {
            Some(0) | None => break,
            Some(a) => a,
        };
        let size = r.u32().ok_or("truncated entry")? as usize;
        let next = r.i + size;
        // infostate, last_updated, pics_token(8), sha1(20), change_number
        r.skip(4 + 4 + 8 + 20 + 4);
        if version >= 0x28 {
            r.skip(20);
        }
        if let Some(Value::Object(mut m)) = vdf::parse_binary(&mut r, strings.as_deref()) {
            let v = m.remove("appinfo").unwrap_or(Value::Object(m));
            out.insert(appid, v);
        }
        r.i = next;
        if r.i >= data.len() {
            break;
        }
    }
    Ok(out)
}

/// Run `f` with the parsed appinfo cache (reloaded when the file changes).
pub fn with_appinfo<T>(root: &Path, f: impl FnOnce(&HashMap<u32, Value>) -> T) -> T {
    let path = root.join("appcache").join("appinfo.vdf");
    let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
    let mut g = APPINFO.lock().unwrap();
    let stale = match &*g {
        Some((t, p, _)) => *t != mtime || *p != path,
        None => true,
    };
    if stale {
        let map = load_appinfo(&path).unwrap_or_default();
        *g = Some((mtime, path, map));
    }
    f(&g.as_ref().unwrap().2)
}

pub fn appinfo(root: &Path, appid: u32) -> Option<Value> {
    with_appinfo(root, |m| m.get(&appid).cloned())
}

/// Lowercased app type from appinfo ("game", "tool", "application", "dlc", ...).
pub fn app_type(info: Option<&Value>) -> Option<String> {
    info?.pointer("/common/type")?.as_str().map(|s| s.to_lowercase())
}

pub fn app_name_from_info(info: Option<&Value>) -> Option<String> {
    info?.pointer("/common/name")?.as_str().map(|s| s.to_string())
}

// ---------------------------------------------------------------- helpers

pub fn human_size(b: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{b} B")
    } else {
        format!("{v:.1} {}", U[i])
    }
}

/// Unix seconds → "YYYY-MM-DD HH:MM:SS UTC" without pulling a date crate.
pub fn fmt_unix(t: u64) -> String {
    let days = (t / 86400) as i64;
    let secs = t % 86400;
    // civil-from-days (Howard Hinnant)
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC", secs / 3600, secs % 3600 / 60, secs % 60)
}

pub fn now_unix() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dates() {
        assert_eq!(fmt_unix(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(fmt_unix(1797071858), "2026-12-12 10:37:38 UTC");
    }
}
