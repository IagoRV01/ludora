//! Online game knowledge for modding: PCGamingWiki (engine, APIs, middleware/anti-cheat,
//! launch options, config/save paths, the wiki's modding sections), Wikidata (engine,
//! programming language) and Thunderstore (mod community). Results are cached in
//! ludora-data/knowledge for 14 days. `mod_guide` merges them with local engine
//! detection and the built-in knowledge base into one "how to mod this game" answer.

use crate::steam::{self, Res};
use crate::{actions, engine, files, kb};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::path::Path;
use std::time::Duration;

const TTL_SECS: u64 = 14 * 86400;
const UA: &str = "ludora/0.1 (+https://github.com/IagoRV01/ludora; game modding helper)";

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(Duration::from_secs(15)).user_agent(UA).build()
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(if b[i] == b'_' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---------------------------------------------------------------- cache

fn cache_path(name: &str) -> std::path::PathBuf {
    files::data_dir().join("knowledge").join(format!("{name}.json"))
}

fn cache_get(name: &str) -> Option<Value> {
    let v: Value = serde_json::from_slice(&std::fs::read(cache_path(name)).ok()?).ok()?;
    let t = v["fetched_unix"].as_u64()?;
    (steam::now_unix().saturating_sub(t) < TTL_SECS).then_some(v)
}

fn cache_put(name: &str, mut v: Value) -> Value {
    v["fetched_unix"] = json!(steam::now_unix());
    v["fetched"] = json!(steam::fmt_unix(steam::now_unix()));
    let p = cache_path(name);
    let _ = std::fs::create_dir_all(p.parent().unwrap());
    let _ = std::fs::write(&p, serde_json::to_vec_pretty(&v).unwrap());
    v
}

// ---------------------------------------------------------------- wikitext helpers

fn strip_refs(s: &str) -> String {
    let r1 = Regex::new(r"(?s)<ref[^>]*?/>").unwrap();
    let r2 = Regex::new(r"(?s)<ref[^>]*>.*?</ref>").unwrap();
    let r3 = Regex::new(r"(?s)<!--.*?-->").unwrap();
    r3.replace_all(&r2.replace_all(&r1.replace_all(s, ""), ""), "").into_owned()
}

fn path_token(t: &str) -> String {
    match t.trim().to_lowercase().as_str() {
        "game" => "<game folder>".into(),
        "appdata" => "%APPDATA%".into(),
        "localappdata" => "%LOCALAPPDATA%".into(),
        "userprofile" => "%USERPROFILE%".into(),
        "userprofile\\documents" | "userprofile/documents" => "%USERPROFILE%\\Documents".into(),
        "steam" => "<Steam folder>".into(),
        "uid" => "<user-id>".into(),
        "hkcu" => "HKEY_CURRENT_USER".into(),
        "hklm" => "HKEY_LOCAL_MACHINE".into(),
        "programdata" => "%PROGRAMDATA%".into(),
        other => format!("<{other}>"),
    }
}

/// Turn PCGamingWiki wikitext into readable plain text, keeping links as "text (url)".
pub fn clean(s: &str) -> String {
    let mut t = strip_refs(s);
    let reps: Vec<(Regex, &str)> = vec![
        (Regex::new(r"\{\{(?:ii|i|\+\+|--|\+|-|mm|~|\?)\}\}\s*").unwrap(), "• "),
        (Regex::new(r"(?i)\{\{p\|([^{}]*)\}\}").unwrap(), "\u{0}P$1\u{0}"),
        (Regex::new(r"(?i)\{\{(?:file|folder|code|key|registry|cmd)\|([^{}|]*)(?:\|[^{}]*)?\}\}").unwrap(), "`$1`"),
        (Regex::new(r"(?i)\{\{Fixbox\|\s*description\s*=\s*").unwrap(), "FIX: "),
        (Regex::new(r"(?i)\|\s*ref\s*=\s*").unwrap(), " "),
        (Regex::new(r"(?i)\|\s*fix\s*=\s*").unwrap(), "\n"),
        (Regex::new(r"\[\[(?:[^\]|]*\|)?([^\]]*)\]\]").unwrap(), "$1"),
        (Regex::new(r"\[(https?://[^\s\]]+)\s+([^\]]+)\]").unwrap(), "$2 ($1)"),
        (Regex::new(r"'''?").unwrap(), ""),
        (Regex::new(r"(?m)^#\s*").unwrap(), "- "),
    ];
    for (re, to) in &reps {
        t = re.replace_all(&t, *to).into_owned();
    }
    // path tokens
    let ptok = Regex::new("\u{0}P([^\u{0}]*)\u{0}").unwrap();
    t = ptok.replace_all(&t, |c: &regex::Captures| path_token(&c[1])).into_owned();
    // drop remaining templates (innermost first)
    let tpl = Regex::new(r"\{\{[^{}]*\}\}").unwrap();
    for _ in 0..6 {
        let n = tpl.replace_all(&t, "").into_owned();
        if n == t {
            break;
        }
        t = n;
    }
    t = t.replace("}}", "").replace("{{", "");
    let lines: Vec<String> = t.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty() && l != "•").collect();
    lines.join("\n")
}

/// Parameters of the first `{{Name ...}}` template (top-level `|key = value`).
fn template_params(w: &str, name: &str) -> Vec<(String, String)> {
    let Some(start) = w.find(&format!("{{{{{name}")) else { return vec![] };
    let b = w.as_bytes();
    let mut depth = 0i32;
    let mut i = start;
    let mut end = w.len();
    while i + 1 < b.len() {
        if b[i] == b'{' && b[i + 1] == b'{' {
            depth += 1;
            i += 2;
            continue;
        }
        if b[i] == b'}' && b[i + 1] == b'}' {
            depth -= 1;
            i += 2;
            if depth == 0 {
                end = i;
                break;
            }
            continue;
        }
        i += 1;
    }
    let body = &w[start + 2 + name.len()..end.saturating_sub(2).max(start + 2 + name.len())];
    // split on top-level pipes
    let mut parts = Vec::new();
    let (mut d, mut cur) = (0i32, String::new());
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        if (c == '{' || c == '[') && chars.peek() == Some(&c) {
            d += 1;
        } else if (c == '}' || c == ']') && chars.peek() == Some(&c) {
            d -= 1;
        }
        if c == '|' && d <= 0 {
            parts.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    parts.push(cur);
    parts
        .into_iter()
        .filter_map(|p| p.split_once('=').map(|(k, v)| (k.trim().to_string(), clean(v.trim()))))
        .filter(|(k, v)| !v.is_empty() && !k.ends_with("notes"))
        .collect()
}

struct Section {
    level: usize,
    title: String,
    raw_title: String,
    body: String,
}

fn sections(w: &str) -> Vec<Section> {
    let re = Regex::new(r"(?m)^(={2,6})\s*(.*?)\s*={2,6}\s*$").unwrap();
    let heads: Vec<(usize, usize, usize, String)> = re
        .captures_iter(w)
        .map(|c| {
            let m = c.get(0).unwrap();
            (m.start(), m.end(), c[1].len(), c[2].to_string())
        })
        .collect();
    let mut out = Vec::new();
    for (i, (_, hend, lvl, title)) in heads.iter().enumerate() {
        let next = heads[i + 1..].iter().find(|h| h.2 <= *lvl).map(|h| h.0).unwrap_or(w.len());
        out.push(Section { level: *lvl, title: clean(title), raw_title: title.clone(), body: w[*hend..next].to_string() });
    }
    out
}

fn trunc(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n).collect::<String>())
    }
}

// ---------------------------------------------------------------- PCGamingWiki

pub fn pcgamingwiki(appid: u32) -> Res<Value> {
    let resp = agent()
        .get(&format!("https://www.pcgamingwiki.com/api/appid.php?appid={appid}"))
        .call()
        .map_err(|e| format!("PCGamingWiki: {e}"))?;
    let final_url = resp.get_url().to_string();
    let title = final_url.split("/wiki/").nth(1).map(url_decode).filter(|t| !t.starts_with("Special:") && !t.is_empty());
    let Some(title) = title else { return Err(format!("PCGamingWiki has no page for app {appid}")) };
    let v: Value = agent()
        .get(&format!("https://www.pcgamingwiki.com/w/api.php?action=parse&page={}&prop=wikitext&format=json&redirects=1", enc(&title)))
        .call()
        .map_err(|e| format!("PCGamingWiki: {e}"))?
        .into_json()
        .map_err(|e| e.to_string())?;
    let w = v.pointer("/parse/wikitext/*").and_then(|x| x.as_str()).ok_or("PCGamingWiki: no wikitext")?;
    let page = v.pointer("/parse/title").and_then(|x| x.as_str()).unwrap_or(&title).to_string();
    let w_noref = strip_refs(w);

    let row = |kind: &str| -> Vec<String> {
        let re = Regex::new(&format!(r"\{{\{{Infobox game/row/{kind}\|([^|}}\n]+)")).unwrap();
        let mut v: Vec<String> = re.captures_iter(&w_noref).map(|c| c[1].trim().to_string()).collect();
        v.dedup();
        v
    };
    let api: Map<String, Value> = template_params(&w_noref, "API")
        .into_iter()
        .filter(|(_, v)| !matches!(v.to_lowercase().as_str(), "unknown" | "n/a" | "false" | "?"))
        .map(|(k, v)| (k, json!(v)))
        .collect();
    let middleware: Map<String, Value> = template_params(&w_noref, "Middleware").into_iter().map(|(k, v)| (k, json!(v))).collect();

    let secs = sections(w);
    let mut launch_options = Vec::new();
    let mut modding = Vec::new();
    let mut tools = Vec::new();
    let link_head = Regex::new(r"^\[(https?://[^\s\]]+)\s+([^\]]+)\]$").unwrap();
    let row_re = Regex::new(r"\{\{Standard table/row\|\s*([^|]+?)\s*\|\s*(.+?)\s*\}\}\s*$").unwrap();
    for s in &secs {
        let tl = s.title.to_lowercase();
        if tl.contains("launch options") || tl.contains("command line") {
            for line in strip_refs(&s.body).lines() {
                if let Some(c) = row_re.captures(line.trim()) {
                    launch_options.push(json!({"option": clean(&c[1]), "description": trunc(&clean(&c[2]), 200)}));
                }
            }
            launch_options.truncate(40);
            let intro = clean(s.body.split("{{Standard table").next().unwrap_or(""));
            if !intro.is_empty() {
                modding.push(json!({"section": s.title, "text": trunc(&intro, 600)}));
            }
            continue;
        }
        if let Some(c) = link_head.captures(s.raw_title.trim()) {
            tools.push(json!({"name": c[2].trim(), "url": &c[1], "notes": trunc(&clean(&s.body), 500)}));
            continue;
        }
        let is_mod = tl.contains("modif") || tl.contains("modding") || tl == "mods" || tl.contains("mod support") || tl.contains("essential improvements") || tl.contains("workshop");
        if is_mod && s.level <= 3 {
            // top section text without its subsections (they are listed separately)
            let own = s.body.split("\n===").next().unwrap_or(&s.body);
            let txt = clean(own);
            if !txt.is_empty() {
                modding.push(json!({"section": s.title, "text": trunc(&txt, 2500)}));
            }
        } else if is_mod || secs.iter().any(|p| p.level < s.level && p.body.contains(&s.body) && { let pt = p.title.to_lowercase(); pt.contains("modif") || pt.contains("essential improvements") }) {
            let txt = clean(&s.body);
            if !txt.is_empty() {
                modding.push(json!({"section": s.title, "text": trunc(&txt, 1500)}));
            }
        }
    }
    let game_data = |kind: &str| -> Vec<String> {
        w.lines()
            .filter(|l| l.trim_start().starts_with(&format!("{{{{Game data/{kind}|Windows|")))
            .map(|l| clean(&l.trim().replacen(&format!("{{{{Game data/{kind}|Windows|"), "", 1)))
            .filter(|s| !s.is_empty())
            .collect()
    };
    Ok(json!({
        "page": page,
        "url": format!("https://www.pcgamingwiki.com/wiki/{}", page.replace(' ', "_")),
        "engines": row("engine"),
        "developers": row("developer"),
        "publishers": row("publisher"),
        "api": api,
        "middleware": middleware,
        "config_paths": game_data("config"),
        "save_paths": game_data("saves"),
        "launch_options": launch_options,
        "tools_from_wiki": tools,
        "modding_sections": modding,
    }))
}

// ---------------------------------------------------------------- Wikidata

pub fn wikidata(appid: u32) -> Res<Value> {
    let q = format!(
        "SELECT ?item ?itemLabel ?engineLabel ?langLabel ?article WHERE {{ ?item wdt:P1733 \"{appid}\". \
         OPTIONAL {{ ?item wdt:P408 ?engine }} OPTIONAL {{ ?item wdt:P277 ?lang }} \
         OPTIONAL {{ ?article schema:about ?item; schema:isPartOf <https://en.wikipedia.org/> }} \
         SERVICE wikibase:label {{ bd:serviceParam wikibase:language \"en\". }} }}"
    );
    let v: Value = agent()
        .get(&format!("https://query.wikidata.org/sparql?format=json&query={}", enc(&q)))
        .set("Accept", "application/sparql-results+json")
        .call()
        .map_err(|e| format!("Wikidata: {e}"))?
        .into_json()
        .map_err(|e| e.to_string())?;
    let rows = v.pointer("/results/bindings").and_then(|b| b.as_array()).cloned().unwrap_or_default();
    if rows.is_empty() {
        return Err(format!("Wikidata has no item with Steam app id {appid}"));
    }
    let qid = Regex::new(r"^Q\d+$").unwrap();
    let mut engines: Vec<String> = Vec::new();
    let mut langs: Vec<String> = Vec::new();
    let mut items: Vec<String> = Vec::new();
    let mut article: Option<String> = None;
    for r in &rows {
        let val = |k: &str| r[k]["value"].as_str().map(|s| s.to_string());
        if let Some(e) = val("engineLabel").filter(|e| !qid.is_match(e)) {
            if !engines.contains(&e) {
                engines.push(e);
            }
        }
        if let Some(l) = val("langLabel").filter(|e| !qid.is_match(e)) {
            if !langs.contains(&l) {
                langs.push(l);
            }
        }
        if let Some(i) = val("item") {
            if !items.contains(&i) {
                items.push(i);
            }
        }
        if article.is_none() {
            article = val("article");
        }
    }
    Ok(json!({"items": items, "engines_and_middleware": engines, "programming_languages": langs, "wikipedia": article}))
}

// ---------------------------------------------------------------- Thunderstore

fn thunderstore_match(name: &str) -> Option<Value> {
    let list = match cache_get("_thunderstore_communities") {
        Some(v) => v,
        None => {
            let mut all = Vec::new();
            let mut url = Some("https://thunderstore.io/api/experimental/community/".to_string());
            let mut guard = 0;
            while let Some(u) = url.take() {
                guard += 1;
                let Ok(r) = agent().get(&u).call() else { break };
                let Ok(v) = r.into_json::<Value>() else { break };
                for c in v["results"].as_array().cloned().unwrap_or_default() {
                    all.push(json!({"id": c["identifier"], "name": c["name"]}));
                }
                url = v.pointer("/pagination/next_link").and_then(|x| x.as_str()).map(|s| s.to_string());
                if guard > 20 {
                    break;
                }
            }
            if all.is_empty() {
                return None;
            }
            cache_put("_thunderstore_communities", json!({"communities": all}))
        }
    };
    let n = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let target = n(name);
    list["communities"].as_array()?.iter().find(|c| c["name"].as_str().map(|x| n(x) == target).unwrap_or(false)).map(|c| {
        json!({"name": c["name"], "url": format!("https://thunderstore.io/c/{}/", c["id"].as_str().unwrap_or("")), "manager": "r2modman / Thunderstore Mod Manager"})
    })
}

// ---------------------------------------------------------------- knowledge (cached)

pub fn knowledge(appid: u32, refresh: bool) -> Value {
    let key = appid.to_string();
    if !refresh {
        if let Some(v) = cache_get(&key) {
            return v;
        }
    }
    let mut errors = Vec::new();
    let pcgw = pcgamingwiki(appid).map_err(|e| errors.push(e)).ok();
    let wd = wikidata(appid).map_err(|e| errors.push(e)).ok();
    let v = json!({"appid": appid, "pcgamingwiki": pcgw, "wikidata": wd, "errors": errors});
    if pcgw.is_some() || wd.is_some() {
        cache_put(&key, v)
    } else {
        v
    }
}

// ---------------------------------------------------------------- mod guide

pub fn mod_guide(root: &Path, appid: u32, name_hint: Option<String>, refresh: bool) -> Res<Value> {
    let inst = actions::installed(root, appid);
    let info = steam::appinfo(root, appid);
    let name = inst.as_ref().map(|a| a.name.clone()).or_else(|| steam::app_name_from_info(info.as_ref())).or(name_hint).unwrap_or_else(|| format!("App {appid}"));
    let local = inst.as_ref().map(|a| engine::detect(&a.install_path()));
    let know = knowledge(appid, refresh);
    let pcgw = know.get("pcgamingwiki").filter(|v| !v.is_null());
    let wd = know.get("wikidata").filter(|v| !v.is_null());

    let online_names: Vec<String> = pcgw
        .and_then(|p| p["engines"].as_array())
        .into_iter()
        .flatten()
        .chain(wd.and_then(|w| w["engines_and_middleware"].as_array()).into_iter().flatten())
        .filter_map(|x| x.as_str().map(|s| s.to_string()))
        .collect();
    let local_kb = local.as_ref().and_then(kb::by_local).filter(|e| e["id"] != "generic_native");
    let online_kb = online_names.iter().find_map(|n| kb::by_name(n));
    let (chosen, basis) = match (local_kb, online_kb) {
        (Some(l), _) => (l, "files in the install folder"),
        (None, Some(o)) => (o, "PCGamingWiki / Wikidata"),
        (None, None) => (kb::by_id("generic_native").unwrap(), "no engine identified: generic native approach"),
    };
    let agree = match (local_kb, online_kb) {
        (Some(l), Some(o)) => Some(l["id"] == o["id"] || (l["id"].as_str().unwrap_or("").starts_with("unity") && o["id"].as_str().unwrap_or("").starts_with("unity"))),
        _ => None,
    };

    // concrete local paths from detection
    let install = inst.as_ref().map(|a| a.install_path());
    let mut local_paths = Vec::new();
    if let (Some(d), Some(ip)) = (&local, &install) {
        for mp in d.pointer("/modding/mod_paths").and_then(|v| v.as_array()).into_iter().flatten() {
            if let Some(p) = mp["path"].as_str() {
                let full = if p.contains('%') || p.contains('<') { p.to_string() } else { ip.join(p).to_string_lossy().to_string() };
                local_paths.push(json!({"path": full, "what": mp["what"]}));
            }
        }
    }

    // PCGamingWiki middleware first; else Steam's own store category 8 ("Valve Anti-Cheat enabled")
    let vac = info.as_ref().and_then(|i| i.pointer("/common/category/category_8")).map(|v| v.as_str() == Some("1") || v.as_u64() == Some(1)).unwrap_or(false);
    let anticheat = pcgw
        .and_then(|p| p.pointer("/middleware/anticheat"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .or_else(|| vac.then(|| "VAC (Steam store category)".to_string()));
    let has_workshop = info.as_ref().and_then(|i| i.pointer("/common/workshop_visible")).and_then(|v| v.as_str()) == Some("1");
    let thunder = thunderstore_match(&name);

    let mut steps: Vec<String> = Vec::new();
    match &inst {
        None => steps.push(format!("The game is not installed on this PC. If the user owns it: client_action action=install app={appid}. Until then only online research is possible.")),
        Some(_) => {
            let vpk = if matches!(chosen["id"].as_str(), Some("source") | Some("source2")) { format!(" and its VPK archives with vpk_list app={appid}") } else { String::new() };
            steps.push(format!("Inspect the original files: files_list app={appid} depth=2{vpk}. game_info app={appid} has launch configs and the local engine detection."))
        }
    }
    if let Some(notes) = kb::game_notes(appid) {
        for n in notes["notes"].as_array().into_iter().flatten().filter_map(|x| x.as_str()) {
            steps.push(format!("Game-specific: {n}"));
        }
    }
    if let Some(s) = chosen["starter"].as_str() {
        steps.push(format!("First mod to try: {s}"));
    }
    steps.push("Write the mod in Ludora's data folder (files_write root=data path=mods/<name>/...), then install it into the game with files_write source_path=... or vpk_pack. Every change is backed up; mod_restore app=<id> undoes all of it.".into());
    steps.push(format!("Test with launch_game app={appid} mode=direct (captures stdout/stderr) and read game_logs app={appid}."));
    if let Some(ac) = &anticheat {
        steps.push(format!("Anti-cheat detected ({ac}): mods only in offline / single-player modes."));
    } else if let Some(w) = chosen["online_warning"].as_str() {
        steps.push(format!("Online safety: {w}"));
    }

    let mut sources = vec![];
    if let Some(p) = pcgw {
        sources.push(p["url"].clone());
    }
    if let Some(w) = wd {
        if let Some(i) = w["items"].as_array().and_then(|a| a.first()) {
            sources.push(i.clone());
        }
        if !w["wikipedia"].is_null() {
            sources.push(w["wikipedia"].clone());
        }
    }

    let q = enc(&name);
    Ok(json!({
        "game": {"appid": appid, "name": name, "installed": inst.is_some(), "install_path": install},
        "engine": {
            "id": chosen["id"],
            "name": chosen["name"],
            "decided_by": basis,
            "detected_locally": local.as_ref().map(|d| d["engine"].clone()),
            "pcgamingwiki": pcgw.map(|p| p["engines"].clone()),
            "wikidata": wd.map(|w| w["engines_and_middleware"].clone()),
            "sources_agree": agree,
            "programming_languages": wd.map(|w| w["programming_languages"].clone()),
        },
        "how_to_mod": {
            "summary": chosen["summary"],
            "steps": chosen["how_mods_work"],
            "scripting": chosen["scripting"],
            "file_formats": chosen["formats"],
            "tools": chosen["tools"],
            "online_warning": chosen["online_warning"],
        },
        "game_specific_notes": kb::game_notes(appid).map(|n| n["notes"].clone()),
        "local_mod_paths": local_paths,
        "local_log_file": local.as_ref().and_then(|d| d.pointer("/modding/log_file").cloned()),
        "from_pcgamingwiki": pcgw.map(|p| json!({
            "page": p["url"],
            "modding_sections": p["modding_sections"],
            "tools_mentioned": p["tools_from_wiki"],
            "launch_options": p["launch_options"],
            "graphics_api": p["api"],
            "middleware": p["middleware"],
            "config_paths": p["config_paths"],
            "save_paths": p["save_paths"],
        })),
        "anticheat": anticheat,
        "community": {
            "steam_workshop": if has_workshop { Some(format!("https://steamcommunity.com/app/{appid}/workshop/")) } else { None },
            "thunderstore": thunder,
            "nexus_search": format!("https://www.nexusmods.com/search?keyword={q}"),
            "moddb_search": format!("https://www.moddb.com/search?q={q}"),
            "engine_hubs": chosen["hubs"],
        },
        "next_steps": steps,
        "sources": sources,
        "online_lookup": {"fetched": know["fetched"], "errors": know["errors"], "cache_days": TTL_SECS / 86400},
        "license_note": "PCGamingWiki text is CC BY-NC-SA 3.0; Wikidata is CC0.",
    }))
}

pub fn engine_guide(name: Option<&str>) -> Res<Value> {
    match name.filter(|n| !n.trim().is_empty()) {
        None => Ok(json!({
            "engines": kb::engines().iter().map(|e| json!({"id": e["id"], "name": e["name"], "examples": e["examples"]})).collect::<Vec<_>>(),
            "hint": "call engine_guide engine=<id or name> for the full guide",
        })),
        Some(n) => {
            let e = kb::by_name(n).ok_or(format!("no guide for engine '{n}'. Call engine_guide without arguments for the list."))?;
            Ok(e.clone())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wikitext_cleanup() {
        let w = "{{ii}} Copy {{file|dinput8.dll}} to {{folder|{{p|game}}}}.<ref>{{Refurl|url=x}}</ref> See [[#OpenIV|OpenIV]] and [https://openiv.com/ OpenIV site].";
        let c = clean(w);
        assert_eq!(c, "• Copy `dinput8.dll` to `<game folder>`. See OpenIV and OpenIV site (https://openiv.com/).");
        let api = template_params("{{API\n|direct3d versions = 11\n|direct3d notes = x\n|vulkan versions =\n|windows 64-bit exe = true\n}}", "API");
        assert_eq!(api, vec![("direct3d versions".to_string(), "11".to_string()), ("windows 64-bit exe".to_string(), "true".to_string())]);
    }
}
