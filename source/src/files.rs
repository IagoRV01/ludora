//! Sandboxed file access inside a game's folders, with automatic backups so every
//! change an agent makes can be listed and reverted (`mod_backups`, `mod_restore`).

use crate::steam::{self, Res};
use base64::Engine as _;
use regex::RegexBuilder;
use serde_json::{json, Map, Value};
use std::path::{Component, Path, PathBuf};

pub fn data_dir() -> PathBuf {
    if let Ok(p) = std::env::var("LUDORA_HOME") {
        return PathBuf::from(p);
    }
    let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf()));
    exe.unwrap_or_else(|| PathBuf::from(".")).join("ludora-data")
}

/// Lexically normalize `rel` under `base`, refusing anything that escapes it.
pub fn resolve(base: &Path, rel: &str) -> Res<PathBuf> {
    let relp = Path::new(rel);
    let rel_norm: PathBuf = if relp.is_absolute() {
        let abs = normalize(relp);
        let b = normalize(base);
        let (al, bl) = (abs.to_string_lossy().to_lowercase(), b.to_string_lossy().to_lowercase());
        let bl = bl.trim_end_matches(['\\', '/']).to_string();
        let inside = al == bl || al.starts_with(&format!("{bl}\\")) || al.starts_with(&format!("{bl}/"));
        if !inside {
            return Err(format!("{} is outside the allowed folder {}", abs.display(), b.display()));
        }
        return Ok(abs);
    } else {
        relp.to_path_buf()
    };
    let mut out = base.to_path_buf();
    let mut depth = 0i32;
    for c in rel_norm.components() {
        match c {
            Component::ParentDir => {
                depth -= 1;
                if depth < 0 {
                    return Err(format!("path '{rel}' escapes the allowed folder"));
                }
                out.pop();
            }
            Component::Normal(p) => {
                depth += 1;
                out.push(p);
            }
            _ => {}
        }
    }
    Ok(out)
}

fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

// ---------------------------------------------------------------- privacy filter

static STEAM_ROOT_LC: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();

fn slash_lc(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/").to_lowercase().trim_end_matches('/').to_string()
}

/// Why a path inside the Steam folder is off limits, if it is. Ludora reads game data
/// only: login/session files, account and profile config, web caches/cookies, personal
/// stats and connection logs are never exposed, whatever root the request uses.
pub fn private_reason(abs: &Path) -> Option<&'static str> {
    let root = STEAM_ROOT_LC.get_or_init(|| steam::steam_root().ok().map(|r| slash_lc(&r)));
    let root = root.as_ref()?;
    let p = slash_lc(abs);
    let rel = if p == *root { "" } else { p.strip_prefix(&format!("{root}/"))? };
    let parts: Vec<&str> = rel.split('/').collect();
    let name = parts.last().copied().unwrap_or("");
    if name.starts_with("ssfn") {
        return Some("login sentry file (account security)");
    }
    if rel.contains("htmlcache") || rel.contains("cookies") || rel.contains("local storage") {
        return Some("web cache / cookies (account session)");
    }
    match parts.first().copied().unwrap_or("") {
        "config" => return Some("client and account config: logins, tokens, profile and friends data"),
        "friends" => return Some("social (friends / chat) client files"),
        "dumps" => return Some("client crash dumps (may contain session memory)"),
        "userdata" if parts.len() >= 3 && matches!(parts[2], "config" | "7") => {
            return Some("account / profile settings (not game data)")
        }
        "appcache" if parts.len() >= 2 && matches!(parts[1], "stats" | "httpcache" | "avatarcache") => {
            return Some("personal stats or web cache (profile data)")
        }
        "logs" if ["connection", "webhelper", "cef", "parental", "remote_connections", "sitelicense"].iter().any(|k| name.contains(k)) => {
            return Some("client log with account/session details")
        }
        _ => {}
    }
    None
}

fn check_private(abs: &Path) -> Res<()> {
    match private_reason(abs) {
        Some(r) => Err(format!("{} is private ({r}). Ludora only reads game data.", abs.display())),
        None => Ok(()),
    }
}

/// Base folder for (appid, root kind).
pub fn root_dir(appid: Option<u32>, root: &str) -> Res<PathBuf> {
    let sroot = steam::steam_root()?;
    match root {
        "data" => Ok(data_dir()),
        "steam" => Ok(sroot),
        r if r.starts_with("instance:") => crate::instances::files_path(appid.ok_or("app is required for an instance root")?, &r["instance:".len()..]),
        "sourcemods" => Ok(sroot.join("steamapps").join("sourcemods")),
        "install" | "" | "workshop" | "userdata" | "cloud" => {
            let appid = appid.ok_or("app is required for this root")?;
            match root {
                "install" | "" => {
                    let app = steam::installed_apps(&sroot)
                        .into_iter()
                        .find(|a| a.appid == appid)
                        .ok_or(format!("app {appid} is not installed"))?;
                    Ok(app.install_path())
                }
                "workshop" => {
                    for lib in steam::libraries(&sroot) {
                        let p = lib.path.join("steamapps").join("workshop").join("content").join(appid.to_string());
                        if p.is_dir() {
                            return Ok(p);
                        }
                    }
                    Err(format!("no workshop content downloaded for {appid}"))
                }
                "userdata" | "cloud" => {
                    let acc = steam::current_account(&sroot).ok_or("no Steam account found")?;
                    Ok(steam::userdata_dir(&sroot, acc).join(appid.to_string()))
                }
                _ => unreachable!(),
            }
        }
        other => Err(format!("unknown root '{other}' (install, workshop, userdata, sourcemods, steam, data)")),
    }
}

pub fn list(base: &Path, rel: &str, depth: usize, pattern: Option<&str>, limit: usize) -> Res<Value> {
    let dir = resolve(base, rel)?;
    check_private(&dir)?;
    if !dir.exists() {
        return Err(format!("{} does not exist", dir.display()));
    }
    let mut hidden = 0usize;
    let mut items = Vec::new();
    let mut total = 0usize;
    let mut total_size = 0u64;
    let walker = walkdir::WalkDir::new(&dir).min_depth(1).max_depth(depth.max(1)).sort_by_file_name().into_iter();
    for e in walker.filter_entry(|e| private_reason(e.path()).is_none()).flatten() {
        let relp = e.path().strip_prefix(base).unwrap_or(e.path()).to_string_lossy().replace('\\', "/");
        if let Some(p) = pattern {
            let name = e.file_name().to_string_lossy();
            if !(crate::vpk::matches(Some(p), &name) || crate::vpk::matches(Some(p), &relp)) {
                continue;
            }
        }
        total += 1;
        let md = e.metadata().ok();
        let size = md.as_ref().filter(|m| m.is_file()).map(|m| m.len());
        total_size += size.unwrap_or(0);
        if items.len() < limit {
            items.push(json!({
                "path": relp,
                "type": if e.file_type().is_dir() { "dir" } else { "file" },
                "size": size,
                "modified": md.and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| steam::fmt_unix(d.as_secs())),
            }));
        }
    }
    hidden += std::fs::read_dir(&dir).map(|rd| rd.flatten().filter(|e| private_reason(&e.path()).is_some()).count()).unwrap_or(0);
    Ok(json!({"base": base, "dir": dir, "count": total, "total_file_bytes": total_size, "truncated": total > items.len(),
              "private_entries_hidden": hidden, "entries": items}))
}

pub fn read(base: &Path, rel: &str, encoding: &str, start_line: usize, max_lines: usize, tail: Option<usize>, max_bytes: usize) -> Res<Value> {
    let p = resolve(base, rel)?;
    check_private(&p)?;
    let bytes = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    let size = bytes.len();
    let looks_binary = bytes.iter().take(8192).any(|&b| b == 0);
    let enc = if encoding == "auto" { if looks_binary { "hex" } else { "text" } } else { encoding };
    match enc {
        "base64" => {
            let slice = &bytes[..size.min(max_bytes)];
            Ok(json!({"path": p, "size": size, "encoding": "base64", "truncated": size > max_bytes, "content": base64::engine::general_purpose::STANDARD.encode(slice)}))
        }
        "hex" => {
            let slice = &bytes[..size.min(max_bytes.min(4096))];
            let mut dump = String::new();
            for (i, chunk) in slice.chunks(16).enumerate() {
                let hex: Vec<String> = chunk.iter().map(|b| format!("{b:02x}")).collect();
                let asc: String = chunk.iter().map(|&b| if (32..127).contains(&b) { b as char } else { '.' }).collect();
                dump.push_str(&format!("{:08x}  {:<48} {}\n", i * 16, hex.join(" "), asc));
            }
            Ok(json!({"path": p, "size": size, "encoding": "hex", "binary": true, "content": dump, "note": "binary file: hex preview of the first bytes; use encoding=base64 for raw data"}))
        }
        _ => {
            let text = String::from_utf8_lossy(&bytes);
            let lines: Vec<&str> = text.lines().collect();
            let n = lines.len();
            let (from, to) = match tail {
                Some(t) => (n.saturating_sub(t), n),
                None => {
                    let f = start_line.saturating_sub(1).min(n);
                    (f, (f + max_lines).min(n))
                }
            };
            let mut out = String::new();
            for (i, l) in lines[from..to].iter().enumerate() {
                out.push_str(&format!("{:>6}| {}\n", from + i + 1, l));
                if out.len() > max_bytes {
                    break;
                }
            }
            Ok(json!({"path": p, "size": size, "total_lines": n, "from_line": from + 1, "to_line": to, "truncated": to < n || from > 0, "content": out}))
        }
    }
}

pub fn search(base: &Path, rel: &str, pattern: &str, file_glob: Option<&str>, max_results: usize, ignore_case: bool) -> Res<Value> {
    let dir = resolve(base, rel)?;
    let re = RegexBuilder::new(pattern).case_insensitive(ignore_case).build().map_err(|e| format!("bad regex: {e}"))?;
    let mut hits = Vec::new();
    let mut files_scanned = 0usize;
    check_private(&dir)?;
    for e in walkdir::WalkDir::new(&dir).into_iter().filter_entry(|e| private_reason(e.path()).is_none()).flatten() {
        if !e.file_type().is_file() {
            continue;
        }
        let relp = e.path().strip_prefix(base).unwrap_or(e.path()).to_string_lossy().replace('\\', "/");
        if let Some(g) = file_glob {
            if !crate::vpk::matches(Some(g), &e.file_name().to_string_lossy()) && !crate::vpk::matches(Some(g), &relp) {
                continue;
            }
        }
        if e.metadata().map(|m| m.len() > 16 * 1024 * 1024).unwrap_or(true) {
            continue;
        }
        let Ok(bytes) = std::fs::read(e.path()) else { continue };
        if bytes.iter().take(4096).any(|&b| b == 0) {
            continue;
        }
        files_scanned += 1;
        let text = String::from_utf8_lossy(&bytes);
        for (i, line) in text.lines().enumerate() {
            if re.is_match(line) {
                let l: String = line.chars().take(300).collect();
                hits.push(json!({"path": relp, "line": i + 1, "text": l}));
                if hits.len() >= max_results {
                    return Ok(json!({"base": base, "files_scanned": files_scanned, "matches": hits, "truncated": true}));
                }
            }
        }
    }
    Ok(json!({"base": base, "files_scanned": files_scanned, "matches": hits, "truncated": false}))
}

// ---------------------------------------------------------------- backups

fn backup_root(appid: Option<u32>) -> PathBuf {
    data_dir().join("backups").join(appid.map(|a| a.to_string()).unwrap_or_else(|| "global".into()))
}

fn load_index(appid: Option<u32>) -> Map<String, Value> {
    std::fs::read(backup_root(appid).join("index.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

fn save_index(appid: Option<u32>, idx: &Map<String, Value>) -> Res<()> {
    let r = backup_root(appid);
    std::fs::create_dir_all(&r).map_err(|e| e.to_string())?;
    std::fs::write(r.join("index.json"), serde_json::to_vec_pretty(idx).unwrap()).map_err(|e| e.to_string())
}

/// Record the original state of `target` before the first change made through ludora.
fn remember_original(appid: Option<u32>, root: &str, base: &Path, target: &Path) -> Res<&'static str> {
    if root == "data" {
        return Ok("not tracked (data folder)");
    }
    let rel = target.strip_prefix(base).unwrap_or(target).to_string_lossy().replace('\\', "/");
    let key = format!("{root}:{rel}");
    let mut idx = load_index(appid);
    if idx.contains_key(&key) {
        return Ok("original already backed up");
    }
    let entry = if target.is_file() {
        let bpath = backup_root(appid).join("files").join(root).join(&rel);
        std::fs::create_dir_all(bpath.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::copy(target, &bpath).map_err(|e| format!("backup failed: {e}"))?;
        json!({"kind": "modified", "root": root, "path": rel, "abs": target, "backup": bpath, "time": steam::fmt_unix(steam::now_unix())})
    } else {
        // topmost folder that does not exist yet: removed again on restore if left empty
        let mut created_root: Option<PathBuf> = None;
        let mut p = target.parent();
        while let Some(d) = p {
            if d.exists() || d == base {
                break;
            }
            created_root = Some(d.to_path_buf());
            p = d.parent();
        }
        json!({"kind": "created", "root": root, "path": rel, "abs": target, "created_dir": created_root, "time": steam::fmt_unix(steam::now_unix())})
    };
    let created = entry["kind"] == "created";
    idx.insert(key, entry);
    save_index(appid, &idx)?;
    Ok(if created { "new file (mod_restore removes it)" } else { "original backed up (mod_restore puts it back)" })
}

pub struct WriteReq<'a> {
    pub appid: Option<u32>,
    pub root: &'a str,
    pub path: &'a str,
    pub content: Option<&'a str>,
    pub content_base64: Option<&'a str>,
    pub source_path: Option<&'a str>,
    pub append: bool,
}

pub fn write(req: WriteReq) -> Res<Value> {
    if req.root == "steam" {
        return Err("the steam root is read-only: write inside a game's folders (install, workshop, userdata, sourcemods) or data".into());
    }
    let base = root_dir(req.appid, req.root)?;
    let target = resolve(&base, req.path)?;
    check_private(&target)?;
    if target.is_dir() {
        return Err(format!("{} is a folder", target.display()));
    }
    let bytes: Vec<u8> = if let Some(c) = req.content {
        c.as_bytes().to_vec()
    } else if let Some(b) = req.content_base64 {
        base64::engine::general_purpose::STANDARD.decode(b.trim()).map_err(|e| format!("bad base64: {e}"))?
    } else if let Some(sp) = req.source_path {
        std::fs::read(sp).map_err(|e| format!("{sp}: {e}"))?
    } else {
        return Err("give one of content, content_base64 or source_path".into());
    };
    let in_instance = req.root.starts_with("instance:");
    let backup = if in_instance {
        // copy-on-write: never write through a hardlink into the real install
        if target.is_file() {
            if req.append {
                let old = std::fs::read(&target).map_err(|e| e.to_string())?;
                std::fs::remove_file(&target).map_err(|e| e.to_string())?;
                std::fs::write(&target, old).map_err(|e| e.to_string())?;
            } else {
                std::fs::remove_file(&target).map_err(|e| e.to_string())?;
            }
        }
        "test instance: original install untouched (hardlink broken before writing)"
    } else {
        remember_original(req.appid, req.root, &base, &target)?
    };
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    if req.append {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&target).map_err(|e| e.to_string())?;
        f.write_all(&bytes).map_err(|e| e.to_string())?;
    } else {
        std::fs::write(&target, &bytes).map_err(|e| format!("{}: {e}", target.display()))?;
    }
    Ok(json!({"written": target, "bytes": bytes.len(), "append": req.append, "backup": backup}))
}

pub fn delete(appid: Option<u32>, root: &str, path: &str) -> Res<Value> {
    if root == "steam" {
        return Err("the steam root is read-only".into());
    }
    let base = root_dir(appid, root)?;
    let target = resolve(&base, path)?;
    check_private(&target)?;
    if !target.is_file() {
        return Err(format!("{} is not a file (only single files can be deleted)", target.display()));
    }
    let backup = if root.starts_with("instance:") { "test instance: only the instance's link was removed" } else { remember_original(appid, root, &base, &target)? };
    std::fs::remove_file(&target).map_err(|e| e.to_string())?;
    Ok(json!({"deleted": target, "backup": backup}))
}

pub fn backups(appid: Option<u32>) -> Value {
    let idx = load_index(appid);
    let items: Vec<Value> = idx
        .values()
        .map(|v| {
            let abs = v["abs"].as_str().map(PathBuf::from);
            let mut v = v.clone();
            v["exists_now"] = json!(abs.map(|p| p.exists()).unwrap_or(false));
            v
        })
        .collect();
    json!({"appid": appid, "changes": items.len(), "items": items, "backup_folder": backup_root(appid)})
}

pub fn restore(appid: Option<u32>, path: Option<&str>) -> Res<Value> {
    let mut idx = load_index(appid);
    let keys: Vec<String> = idx
        .keys()
        .filter(|k| match path {
            None | Some("") | Some("*") => true,
            Some(p) => {
                let p = p.replace('\\', "/");
                k.split_once(':').map(|(_, r)| r == p || r.starts_with(&format!("{p}/"))).unwrap_or(false) || *k == &p
            }
        })
        .cloned()
        .collect();
    if keys.is_empty() {
        return Err("nothing to restore (no tracked changes match)".into());
    }
    let mut done = Vec::new();
    for k in keys {
        let v = idx.remove(&k).unwrap();
        let abs = PathBuf::from(v["abs"].as_str().unwrap_or_default());
        let res = match v["kind"].as_str() {
            Some("modified") => {
                let b = PathBuf::from(v["backup"].as_str().unwrap_or_default());
                if let Some(parent) = abs.parent() {
                    std::fs::create_dir_all(parent).ok();
                }
                std::fs::copy(&b, &abs).map(|_| "restored original").map_err(|e| e.to_string())
            }
            _ => {
                let r = if abs.exists() {
                    std::fs::remove_file(&abs).map(|_| "removed (file was created by a mod)").map_err(|e| e.to_string())
                } else {
                    Ok("already gone")
                };
                if let Some(top) = v["created_dir"].as_str().map(PathBuf::from) {
                    let mut d = abs.parent().map(|p| p.to_path_buf());
                    while let Some(dir) = d {
                        if !dir.starts_with(&top) || std::fs::remove_dir(&dir).is_err() {
                            break; // not ours, or not empty
                        }
                        if dir == top {
                            break;
                        }
                        d = dir.parent().map(|p| p.to_path_buf());
                    }
                }
                r
            }
        };
        match res {
            Ok(s) => done.push(json!({"path": k, "result": s})),
            Err(e) => {
                done.push(json!({"path": k, "error": e}));
                idx.insert(k, v);
            }
        }
    }
    save_index(appid, &idx)?;
    Ok(json!({"restored": done, "remaining_tracked_changes": idx.len()}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sandbox() {
        let b = Path::new("C:/games/x");
        assert!(resolve(b, "../y").is_err());
        assert!(resolve(b, "a/../../y").is_err());
        assert!(resolve(b, "a/../b.txt").is_ok());
        assert!(resolve(b, "C:/games/other/z").is_err());
    }
}
