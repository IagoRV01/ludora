//! Public Steam web endpoints: store search, app details, workshop titles and
//! (with the user's own Web API key) the exact owned-games list.

use crate::steam::Res;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(Duration::from_secs(12)).user_agent("steamai/0.1").build()
}

fn get(url: &str) -> Res<Value> {
    agent().get(url).call().map_err(|e| format!("request failed: {e}"))?.into_json().map_err(|e| format!("bad json: {e}"))
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub fn search(term: &str, cc: &str, lang: &str) -> Res<Value> {
    let v = get(&format!("https://store.steampowered.com/api/storesearch/?term={}&cc={}&l={}", enc(term), enc(cc), enc(lang)))?;
    let items: Vec<Value> = v["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|i| {
            json!({
                "appid": i["id"],
                "name": i["name"],
                "type": i["type"],
                "price": i["price"].get("final").and_then(|p| p.as_u64()).map(|p| format!("{:.2} {}", p as f64 / 100.0, i["price"]["currency"].as_str().unwrap_or(""))),
                "free_or_no_price": i["price"].is_null(),
                "platforms": i["platforms"],
                "metascore": i["metascore"],
            })
        })
        .collect();
    Ok(json!({"term": term, "count": items.len(), "results": items}))
}

pub fn details(appid: u32, cc: &str, lang: &str) -> Res<Value> {
    let v = get(&format!("https://store.steampowered.com/api/appdetails?appids={appid}&cc={}&l={}", enc(cc), enc(lang)))?;
    let entry = &v[appid.to_string()];
    if entry["success"] != json!(true) {
        return Err(format!("store has no public page for {appid}"));
    }
    let d = &entry["data"];
    let strip = |s: &str| -> String {
        let mut out = String::new();
        let mut tag = false;
        for c in s.chars() {
            match c {
                '<' => tag = true,
                '>' => tag = false,
                _ if !tag => out.push(c),
                _ => {}
            }
        }
        out.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    Ok(json!({
        "appid": appid,
        "name": d["name"],
        "type": d["type"],
        "is_free": d["is_free"],
        "short_description": d["short_description"],
        "about": d["about_the_game"].as_str().map(|s| strip(s).chars().take(1500).collect::<String>()),
        "developers": d["developers"],
        "publishers": d["publishers"],
        "price": d["price_overview"]["final_formatted"],
        "release_date": d["release_date"]["date"],
        "coming_soon": d["release_date"]["coming_soon"],
        "platforms": d["platforms"],
        "genres": d["genres"].as_array().map(|g| g.iter().filter_map(|x| x["description"].as_str()).collect::<Vec<_>>()),
        "categories": d["categories"].as_array().map(|g| g.iter().filter_map(|x| x["description"].as_str()).collect::<Vec<_>>()),
        "metacritic": d["metacritic"]["score"],
        "dlc_count": d["dlc"].as_array().map(|a| a.len()),
        "pc_requirements_min": d["pc_requirements"]["minimum"].as_str().map(strip),
        "header_image": d["header_image"],
        "website": d["website"],
    }))
}

pub fn owned_games(key: &str, steamid: u64) -> Res<Vec<Value>> {
    let v = get(&format!(
        "https://api.steampowered.com/IPlayerService/GetOwnedGames/v1/?key={}&steamid={steamid}&include_appinfo=1&include_played_free_games=1",
        enc(key)
    ))?;
    v["response"]["games"].as_array().cloned().ok_or_else(|| "Web API returned no games (profile game details private, or bad key)".into())
}

pub fn workshop_titles(ids: &[String]) -> Res<HashMap<String, String>> {
    let mut form: Vec<(String, String)> = vec![("itemcount".into(), ids.len().to_string())];
    for (i, id) in ids.iter().enumerate() {
        form.push((format!("publishedfileids[{i}]"), id.clone()));
    }
    let pairs: Vec<(&str, &str)> = form.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    let v: Value = agent()
        .post("https://api.steampowered.com/ISteamRemoteStorage/GetPublishedFileDetails/v1/")
        .send_form(&pairs)
        .map_err(|e| e.to_string())?
        .into_json()
        .map_err(|e| e.to_string())?;
    let mut out = HashMap::new();
    for d in v["response"]["publishedfiledetails"].as_array().cloned().unwrap_or_default() {
        if let (Some(id), Some(t)) = (d["publishedfileid"].as_str(), d["title"].as_str()) {
            out.insert(id.to_string(), t.to_string());
        }
    }
    Ok(out)
}
