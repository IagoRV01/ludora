//! Steam Workshop upload through the official Steamworks API (ISteamUGC), using the
//! steam_api64.dll that ships with the target game and the Steam client the user is
//! already signed in to. No passwords, no web scraping.
//!
//! Policy (owner's decision): every upload is PRIVATE. Friends-only, unlisted and public
//! are refused; the human reviews the item on its Workshop page and changes visibility there.
//!
//! The Steamworks session runs in a short-lived child process (`ludora __workshop_worker`)
//! with SteamAppId set to the target game, so the MCP server itself never becomes "the game".

use crate::steam::{self, Res};
use crate::{actions, files};
use serde_json::{json, Value};
use std::ffi::{c_char, c_void, CString};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct UploadReq {
    pub appid: u32,
    pub item_id: Option<u64>,
    pub content_dir: PathBuf,
    pub title: Option<String>,
    pub description: Option<String>,
    pub preview: Option<PathBuf>,
    pub tags: Vec<String>,
    pub change_note: String,
    pub visibility: String,
    pub dry_run: bool,
}

fn vis_code(v: &str) -> Res<i32> {
    match v {
        "private" | "" => Ok(2),
        o => Err(format!("visibility '{o}' refused: Ludora always uploads as private. The human reviews the item on its Workshop page and changes the visibility there.")),
    }
}

/// steam_api64.dll from the game's folder (any build works for ISteamUGC), else from any installed game.
fn find_steam_api(root: &Path, appid: u32) -> Option<PathBuf> {
    let name = if cfg!(windows) { "steam_api64.dll" } else { "libsteam_api.so" };
    let mut dirs: Vec<PathBuf> = actions::installed(root, appid).map(|a| vec![a.install_path()]).unwrap_or_default();
    dirs.extend(steam::installed_apps(root).into_iter().map(|a| a.install_path()));
    for d in dirs {
        for e in walkdir::WalkDir::new(&d).max_depth(5).into_iter().flatten() {
            if e.file_name().to_string_lossy().eq_ignore_ascii_case(name) {
                return Some(e.path().to_path_buf());
            }
        }
    }
    None
}

fn uploads_file() -> PathBuf {
    files::data_dir().join("workshop_uploads.json")
}

pub fn my_uploads(appid: Option<u32>) -> Value {
    let all: Vec<Value> = std::fs::read(uploads_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let items: Vec<Value> = all.into_iter().filter(|v| appid.map(|a| v["appid"].as_u64() == Some(a as u64)).unwrap_or(true)).collect();
    json!({"count": items.len(), "items": items, "note": "Items uploaded through Ludora. Open the url to review, edit or make an item public (only a human should do that)."})
}

fn record(v: &Value) {
    let mut all: Vec<Value> = std::fs::read(uploads_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let id = v["item_id"].clone();
    all.retain(|x| x["item_id"] != id);
    all.push(v.clone());
    let _ = std::fs::create_dir_all(files::data_dir());
    let _ = std::fs::write(uploads_file(), serde_json::to_vec_pretty(&all).unwrap());
}

/// Called by the tool: validates, then runs the worker process.
pub fn upload(root: &Path, req: UploadReq) -> Res<Value> {
    let vis = vis_code(&req.visibility)?;
    if !req.content_dir.is_dir() {
        return Err(format!("content folder {} does not exist", req.content_dir.display()));
    }
    let (nfiles, bytes) = walkdir::WalkDir::new(&req.content_dir).into_iter().flatten().filter(|e| e.file_type().is_file()).fold((0usize, 0u64), |(n, b), e| (n + 1, b + e.metadata().map(|m| m.len()).unwrap_or(0)));
    if nfiles == 0 {
        return Err("content folder is empty".into());
    }
    if req.item_id.is_none() && req.title.as_deref().unwrap_or("").trim().is_empty() {
        return Err("a title is required for a new item".into());
    }
    if let Some(p) = &req.preview {
        if !p.is_file() {
            return Err(format!("preview image {} not found", p.display()));
        }
    }
    if actions::steam_running().is_none() {
        return Err("the Steam client is not running; start it (client_action action=start) and make sure the user is signed in".into());
    }
    let dll = find_steam_api(root, req.appid).ok_or("no steam_api64.dll found in any installed game")?;
    let job = json!({
        "dll": dll, "appid": req.appid, "item_id": req.item_id, "content_dir": req.content_dir.canonicalize().unwrap_or(req.content_dir.clone()),
        "title": req.title, "description": req.description, "preview": req.preview, "tags": req.tags,
        "change_note": req.change_note, "visibility": vis, "dry_run": req.dry_run,
    });
    let job_file = files::data_dir().join("workshop_job.json");
    std::fs::create_dir_all(files::data_dir()).map_err(|e| e.to_string())?;
    std::fs::write(&job_file, serde_json::to_vec(&job).unwrap()).map_err(|e| e.to_string())?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut child = std::process::Command::new(exe)
        .arg("__workshop_worker")
        .arg(&job_file)
        .env("SteamAppId", req.appid.to_string())
        .env("SteamGameId", req.appid.to_string())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let t0 = Instant::now();
    loop {
        if let Some(_st) = child.try_wait().map_err(|e| e.to_string())? {
            break;
        }
        if t0.elapsed() > Duration::from_secs(30 * 60) {
            let _ = child.kill();
            return Err("upload timed out after 30 minutes".into());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&job_file);
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.trim_start().starts_with('{')).unwrap_or("");
    let mut v: Value = serde_json::from_str(line).map_err(|_| format!("worker failed: {} {}", text.trim(), String::from_utf8_lossy(&out.stderr).trim()))?;
    if let Some(e) = v.get("error").and_then(|e| e.as_str()) {
        return Err(e.to_string());
    }
    v["content_files"] = json!(nfiles);
    v["content_size"] = json!(steam::human_size(bytes));
    if !req.dry_run {
        let rec = json!({"appid": req.appid, "item_id": v["item_id"], "title": req.title, "visibility": req.visibility, "url": v["url"],
                         "content_dir": req.content_dir, "uploaded": steam::fmt_unix(steam::now_unix())});
        record(&rec);
    }
    Ok(v)
}

/// Download (install) a Workshop item through the signed-in Steam client (ISteamUGC::DownloadItem).
/// Works for public items and for the user's own private ones. The files land in
/// <library>/steamapps/workshop/content/<appid>/<id>/.
pub fn download(root: &Path, appid: u32, item: u64) -> Res<Value> {
    if actions::steam_running().is_none() {
        return Err("the Steam client is not running".into());
    }
    let dll = find_steam_api(root, appid).ok_or("no steam_api64.dll found in any installed game")?;
    let job = json!({"op": "download", "dll": dll, "appid": appid, "item_id": item});
    let job_file = files::data_dir().join("workshop_job.json");
    std::fs::create_dir_all(files::data_dir()).map_err(|e| e.to_string())?;
    std::fs::write(&job_file, serde_json::to_vec(&job).unwrap()).map_err(|e| e.to_string())?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let out = std::process::Command::new(exe)
        .arg("__workshop_worker")
        .arg(&job_file)
        .env("SteamAppId", appid.to_string())
        .env("SteamGameId", appid.to_string())
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&job_file);
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().rev().find(|l| l.trim_start().starts_with('{')).unwrap_or("");
    let v: Value = serde_json::from_str(line).map_err(|_| format!("worker failed: {}", text.trim()))?;
    if let Some(e) = v.get("error").and_then(|e| e.as_str()) {
        return Err(e.to_string());
    }
    Ok(v)
}

// ---------------------------------------------------------------- worker (child process)

#[repr(C)]
struct CreateItemResult {
    result: i32,
    item: u64,
    needs_agreement: bool,
}
#[repr(C)]
struct SubmitItemUpdateResult {
    result: i32,
    needs_agreement: bool,
    item: u64,
}
#[repr(C)]
struct ParamStringArray {
    strings: *const *const c_char,
    count: i32,
}

type FnBool = unsafe extern "C" fn() -> bool;
type FnInitFlat = unsafe extern "C" fn(*mut c_char) -> i32;
type FnVoid = unsafe extern "C" fn();
type FnPtr = unsafe extern "C" fn() -> *mut c_void;

fn eresult(r: i32) -> String {
    match r {
        1 => "OK".into(),
        2 => "Fail".into(),
        8 => "InvalidParam".into(),
        9 => "FileNotFound".into(),
        15 => "AccessDenied (does the account own the game / is Workshop upload allowed?)".into(),
        16 => "Timeout".into(),
        17 => "Banned".into(),
        25 => "LimitExceeded".into(),
        33 => "InsufficientPrivilege (limited Steam account? accounts must have spent $5 to upload)".into(),
        44 => "DiskFull / quota exceeded".into(),
        84 => "RateLimitExceeded".into(),
        o => format!("EResult {o}"),
    }
}

pub fn worker(job_file: &str) -> Value {
    match worker_inner(job_file) {
        Ok(v) => v,
        Err(e) => json!({"error": e}),
    }
}

fn worker_inner(job_file: &str) -> Res<Value> {
    let job: Value = serde_json::from_slice(&std::fs::read(job_file).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let dll = job["dll"].as_str().ok_or("no dll")?;
    let appid = job["appid"].as_u64().ok_or("no appid")? as u32;
    unsafe {
        let lib = libloading::Library::new(dll).map_err(|e| format!("cannot load {dll}: {e}"))?;
        // init
        let mut init_ok = false;
        let mut init_msg = String::new();
        if let Ok(f) = lib.get::<FnInitFlat>(b"SteamAPI_InitFlat\0") {
            let mut buf = [0 as c_char; 1024];
            let r = f(buf.as_mut_ptr());
            init_ok = r == 0;
            init_msg = std::ffi::CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned();
        } else if let Ok(f) = lib.get::<FnBool>(b"SteamAPI_Init\0") {
            init_ok = f();
        }
        if !init_ok {
            return Err(format!("Steamworks init failed for app {appid}: {init_msg} (Steam must be running, signed in, and the account must own the game)"));
        }
        let shutdown = lib.get::<FnVoid>(b"SteamAPI_Shutdown\0").ok().map(|s| *s);
        let run_callbacks = *lib.get::<FnVoid>(b"SteamAPI_RunCallbacks\0").map_err(|e| e.to_string())?;
        let accessor = |prefix: &str, range: std::ops::RangeInclusive<u32>| -> Option<*mut c_void> {
            for v in range.rev() {
                let name = format!("{prefix}{v:03}\0");
                if let Ok(f) = lib.get::<FnPtr>(name.as_bytes()) {
                    let p = f();
                    if !p.is_null() {
                        return Some(p);
                    }
                }
            }
            None
        };
        let ugc = accessor("SteamAPI_SteamUGC_v", 1..=40).ok_or("ISteamUGC interface not found in this steam_api64.dll")?;
        let utils = accessor("SteamAPI_SteamUtils_v", 1..=20).ok_or("ISteamUtils interface not found")?;

        macro_rules! sym {
            ($name:literal, $t:ty) => {
                *lib.get::<$t>(concat!($name, "\0").as_bytes()).map_err(|e| format!("{}: {e}", $name))?
            };
        }
        let is_done = sym!("SteamAPI_ISteamUtils_IsAPICallCompleted", unsafe extern "C" fn(*mut c_void, u64, *mut bool) -> bool);
        let get_result = sym!("SteamAPI_ISteamUtils_GetAPICallResult", unsafe extern "C" fn(*mut c_void, u64, *mut c_void, i32, i32, *mut bool) -> bool);
        let wait = |call: u64, out: *mut c_void, size: i32, id: i32, timeout: Duration, mut progress: Option<&mut dyn FnMut()>| -> Res<()> {
            if call == 0 {
                return Err("Steam refused the API call (k_uAPICallInvalid)".into());
            }
            let t0 = Instant::now();
            loop {
                run_callbacks();
                let mut failed = false;
                if is_done(utils, call, &mut failed) {
                    let mut f2 = false;
                    if !get_result(utils, call, out, size, id, &mut f2) || failed || f2 {
                        return Err("Steam API call failed".into());
                    }
                    return Ok(());
                }
                if let Some(p) = progress.as_mut() {
                    p();
                }
                if t0.elapsed() > timeout {
                    return Err("Steam API call timed out".into());
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        };

        if job["op"].as_str() == Some("download") {
            let item = job["item_id"].as_u64().ok_or("no item id")?;
            let dl = sym!("SteamAPI_ISteamUGC_DownloadItem", unsafe extern "C" fn(*mut c_void, u64, bool) -> bool);
            let state = sym!("SteamAPI_ISteamUGC_GetItemState", unsafe extern "C" fn(*mut c_void, u64) -> u32);
            let info = sym!("SteamAPI_ISteamUGC_GetItemInstallInfo", unsafe extern "C" fn(*mut c_void, u64, *mut u64, *mut c_char, u32, *mut u32) -> bool);
            if !dl(ugc, item, true) {
                return Err(format!("Steam refused to download item {item} (wrong id, hidden item or not a Workshop item of app {appid})"));
            }
            let t0 = Instant::now();
            loop {
                run_callbacks();
                let st = state(ugc, item);
                // k_EItemStateInstalled = 4, NeedsUpdate = 8, Downloading = 16, DownloadPending = 32
                if st & 4 != 0 && st & (8 | 16 | 32) == 0 {
                    break;
                }
                if t0.elapsed() > Duration::from_secs(600) {
                    return Err(format!("download of {item} timed out (state {st})"));
                }
                std::thread::sleep(Duration::from_millis(250));
            }
            let mut size = 0u64;
            let mut ts = 0u32;
            let mut buf = vec![0 as c_char; 1024];
            let ok = info(ugc, item, &mut size, buf.as_mut_ptr(), 1024, &mut ts);
            let folder = std::ffi::CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned();
            if let Some(s) = shutdown {
                s();
            }
            if !ok {
                return Err("downloaded, but Steam reported no install folder".into());
            }
            let files: Vec<String> = std::fs::read_dir(&folder).map(|rd| rd.flatten().take(30).map(|e| e.file_name().to_string_lossy().to_string()).collect()).unwrap_or_default();
            return Ok(json!({"downloaded": true, "item_id": item.to_string(), "folder": folder, "size": crate::steam::human_size(size), "files": files,
                             "note": "Ludora's CS2 mod menu lists skins found in downloaded Workshop items (folders with a skin.json)."}));
        }
        if job["dry_run"].as_bool() == Some(true) {
            if let Some(s) = shutdown {
                s();
            }
            return Ok(json!({"dry_run": true, "ready": true, "steam_api": dll, "appid": appid,
                             "note": "Steamworks initialised with the signed-in account and ISteamUGC is available; no item was created."}));
        }

        // create the item if needed
        let mut created = false;
        let mut needs_agreement = false;
        let item: u64 = match job["item_id"].as_u64() {
            Some(id) => id,
            None => {
                let create = sym!("SteamAPI_ISteamUGC_CreateItem", unsafe extern "C" fn(*mut c_void, u32, i32) -> u64);
                let call = create(ugc, appid, 0);
                let mut r = CreateItemResult { result: 0, item: 0, needs_agreement: false };
                wait(call, &mut r as *mut _ as *mut c_void, std::mem::size_of::<CreateItemResult>() as i32, 3403, Duration::from_secs(60), None)?;
                if r.result != 1 {
                    return Err(format!("CreateItem failed: {}", eresult(r.result)));
                }
                created = true;
                needs_agreement = r.needs_agreement;
                r.item
            }
        };

        let start = sym!("SteamAPI_ISteamUGC_StartItemUpdate", unsafe extern "C" fn(*mut c_void, u32, u64) -> u64);
        let set_str = |name: &str, handle: u64, s: &str| -> Res<()> {
            let f = *lib.get::<unsafe extern "C" fn(*mut c_void, u64, *const c_char) -> bool>(format!("{name}\0").as_bytes()).map_err(|e| format!("{name}: {e}"))?;
            let c = CString::new(s).map_err(|e| e.to_string())?;
            if f(ugc, handle, c.as_ptr()) { Ok(()) } else { Err(format!("{name} rejected the value")) }
        };
        let handle = start(ugc, appid, item);
        if let Some(t) = job["title"].as_str().filter(|s| !s.is_empty()) {
            set_str("SteamAPI_ISteamUGC_SetItemTitle", handle, t)?;
        }
        if let Some(d) = job["description"].as_str() {
            set_str("SteamAPI_ISteamUGC_SetItemDescription", handle, d)?;
        }
        set_str("SteamAPI_ISteamUGC_SetItemContent", handle, job["content_dir"].as_str().unwrap_or_default())?;
        if let Some(p) = job["preview"].as_str() {
            set_str("SteamAPI_ISteamUGC_SetItemPreview", handle, p)?;
        }
        let set_vis = sym!("SteamAPI_ISteamUGC_SetItemVisibility", unsafe extern "C" fn(*mut c_void, u64, i32) -> bool);
        let vis = job["visibility"].as_i64().unwrap_or(2) as i32;
        if !set_vis(ugc, handle, vis) {
            return Err("SetItemVisibility failed".into());
        }
        let tags: Vec<CString> = job["tags"].as_array().into_iter().flatten().filter_map(|t| t.as_str()).filter_map(|t| CString::new(t).ok()).collect();
        if !tags.is_empty() {
            let ptrs: Vec<*const c_char> = tags.iter().map(|t| t.as_ptr()).collect();
            let arr = ParamStringArray { strings: ptrs.as_ptr(), count: ptrs.len() as i32 };
            // newer SDKs take a 4th bAllowAdminTags argument; passing it is harmless for older ones (x64 ABI)
            let set_tags = sym!("SteamAPI_ISteamUGC_SetItemTags", unsafe extern "C" fn(*mut c_void, u64, *const ParamStringArray, bool) -> bool);
            set_tags(ugc, handle, &arr, false);
        }
        let submit = sym!("SteamAPI_ISteamUGC_SubmitItemUpdate", unsafe extern "C" fn(*mut c_void, u64, *const c_char) -> u64);
        let progress_fn = lib.get::<unsafe extern "C" fn(*mut c_void, u64, *mut u64, *mut u64) -> i32>(b"SteamAPI_ISteamUGC_GetItemUpdateProgress\0").ok().map(|f| *f);
        let note = CString::new(job["change_note"].as_str().unwrap_or("Uploaded by Ludora")).unwrap();
        let call = submit(ugc, handle, note.as_ptr());
        let mut r = SubmitItemUpdateResult { result: 0, needs_agreement: false, item: 0 };
        let mut last = Instant::now();
        let mut prog = || {
            if let Some(f) = progress_fn {
                if last.elapsed() > Duration::from_secs(5) {
                    let (mut done, mut total) = (0u64, 0u64);
                    let st = f(ugc, handle, &mut done, &mut total);
                    eprintln!("upload status {st}: {done}/{total} bytes");
                    last = Instant::now();
                }
            }
        };
        wait(call, &mut r as *mut _ as *mut c_void, std::mem::size_of::<SubmitItemUpdateResult>() as i32, 3404, Duration::from_secs(29 * 60), Some(&mut prog))?;
        if let Some(s) = shutdown {
            s();
        }
        if r.result != 1 {
            return Err(format!("SubmitItemUpdate failed: {} (item {item}{})", eresult(r.result), if created { ", created but empty" } else { "" }));
        }
        let vis_name = if vis == 2 { "private" } else { "other" };
        Ok(json!({
            "uploaded": true,
            "item_id": item.to_string(),
            "created_new_item": created,
            "visibility": vis_name,
            "url": format!("https://steamcommunity.com/sharedfiles/filedetails/?id={item}"),
            "needs_workshop_legal_agreement": needs_agreement || r.needs_agreement,
            "next": if needs_agreement || r.needs_agreement {
                "The account has not accepted the Steam Workshop legal agreement: the item stays hidden until the human accepts it on the item page."
            } else {
                "Stored on the Workshop. A human can review it at the url and change visibility to public there."
            },
        }))
    }
}
