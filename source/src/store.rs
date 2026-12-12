//! Public Steam web endpoints: store search, app details, workshop titles and
//! (with the user's own Web API key) the exact owned-games list.

use crate::steam::Res;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(Duration::from_secs(12)).user_agent("ludora/0.1").build()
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

// ---------------------------------------------------------------- discovery

static TAGS: std::sync::Mutex<Option<Vec<(u64, String)>>> = std::sync::Mutex::new(None);

/// Store tag ids and names (cached for the life of the process).
pub fn popular_tags() -> Res<Vec<(u64, String)>> {
    let mut g = TAGS.lock().unwrap();
    if let Some(t) = &*g {
        return Ok(t.clone());
    }
    let v = get("https://store.steampowered.com/tagdata/populartags/english")?;
    let tags: Vec<(u64, String)> = v
        .as_array()
        .ok_or("bad tag list")?
        .iter()
        .filter_map(|t| Some((t["tagid"].as_u64()?, t["name"].as_str()?.to_string())))
        .collect();
    *g = Some(tags.clone());
    Ok(tags)
}

pub fn tag_name(tags: &[(u64, String)], id: u64) -> String {
    tags.iter().find(|(i, _)| *i == id).map(|(_, n)| n.clone()).unwrap_or_else(|| format!("tag {id}"))
}

pub fn tag_ids_from_names(names: &[String]) -> Res<(Vec<u64>, Vec<String>)> {
    let tags = popular_tags()?;
    let mut ids = Vec::new();
    let mut unknown = Vec::new();
    for n in names {
        let q = n.trim().to_lowercase();
        match tags.iter().find(|(_, t)| t.to_lowercase() == q).or_else(|| tags.iter().find(|(_, t)| t.to_lowercase().contains(&q))) {
            Some((id, _)) => ids.push(*id),
            None => unknown.push(n.clone()),
        }
    }
    Ok((ids, unknown))
}

fn html_unescape(s: &str) -> String {
    s.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&trade;", "™").replace("&reg;", "®")
}

/// Store search results page (JSON wrapper around HTML rows). Games only.
pub fn search_tags(tag_ids: &[u64], term: Option<&str>, sort: &str, max_price: Option<u64>, count: usize, cc: &str, lang: &str) -> Res<(u64, Vec<Value>)> {
    let tags = tag_ids.iter().map(|t| t.to_string()).collect::<Vec<_>>().join(",");
    let sort_by = match sort {
        "reviews" => "Reviews_DESC",
        "release" => "Released_DESC",
        "price" => "Price_ASC",
        "top_sellers" => "_ASC&filter=topsellers",
        _ => "_ASC",
    };
    let mut url = format!(
        "https://store.steampowered.com/search/results/?query&start=0&count={count}&category1=998&infinite=1&cc={}&l={}&sort_by={sort_by}",
        enc(cc),
        enc(lang)
    );
    if !tags.is_empty() {
        url.push_str(&format!("&tags={tags}"));
    }
    if let Some(t) = term.filter(|t| !t.is_empty()) {
        url.push_str(&format!("&term={}", enc(t)));
    }
    if let Some(p) = max_price {
        url.push_str(&format!("&maxprice={p}"));
    }
    let v = get(&url)?;
    let total = v["total_count"].as_u64().unwrap_or(0);
    let html = v["results_html"].as_str().unwrap_or("");
    let re_row = regex::Regex::new(r#"(?s)<a href="[^"]*"\s+(?:data-ds-[^>]*?)?data-ds-appid="(\d+)".*?</a>"#).unwrap();
    let re_title = regex::Regex::new(r#"<span class="title">(.*?)</span>"#).unwrap();
    let re_price = regex::Regex::new(r#"discount_final_price[^>]*>([^<]*)<"#).unwrap();
    let re_review = regex::Regex::new(r#"data-tooltip-html="([^"&]*)&lt;br&gt;(\d+)% of the ([\d,]+) user reviews"#).unwrap();
    let re_date = regex::Regex::new(r#"search_released[^>]*>\s*([^<]*?)\s*<"#).unwrap();
    let re_tags = regex::Regex::new(r#"data-ds-tagids="\[([\d,]*)\]""#).unwrap();
    let mut out = Vec::new();
    for row in re_row.captures_iter(html) {
        let block = row.get(0).unwrap().as_str();
        let appid: u64 = row[1].parse().unwrap_or(0);
        let review = re_review.captures(block);
        out.push(json!({
            "appid": appid,
            "name": re_title.captures(block).map(|c| html_unescape(&c[1])),
            "price": re_price.captures(block).map(|c| html_unescape(c[1].trim())).filter(|s| !s.is_empty()),
            "reviews": review.as_ref().map(|c| json!({"summary": html_unescape(&c[1]), "positive_percent": c[2].parse::<u64>().ok(), "count": c[3].replace(',', "").parse::<u64>().ok()})),
            "released": re_date.captures(block).map(|c| c[1].to_string()).filter(|s| !s.is_empty()),
            "_tags": re_tags.captures(block).map(|c| c[1].split(',').filter_map(|x| x.parse::<u64>().ok()).collect::<Vec<_>>()).unwrap_or_default(),
            "store_url": format!("https://store.steampowered.com/app/{appid}/"),
        }));
    }
    Ok((total, out))
}

/// Front-page lists: top_sellers, new_releases, specials, coming_soon.
pub fn browse(list: &str, cc: &str, lang: &str) -> Res<Value> {
    let v = get(&format!("https://store.steampowered.com/api/featuredcategories?cc={}&l={}", enc(cc), enc(lang)))?;
    let items = v[list]["items"].as_array().ok_or(format!("unknown list '{list}' (top_sellers, new_releases, specials, coming_soon)"))?;
    let mut seen = std::collections::HashSet::new();
    let rows: Vec<Value> = items
        .iter()
        .filter(|i| seen.insert(i["id"].as_u64()))
        .map(|i| {
            let cur = i["currency"].as_str().unwrap_or("");
            let price = |k: &str| i[k].as_u64().map(|p| format!("{:.2} {cur}", p as f64 / 100.0));
            json!({
                "appid": i["id"],
                "name": i["name"],
                "price": price("final_price"),
                "original_price": if i["discounted"] == json!(true) { price("original_price") } else { None },
                "discount_percent": i["discount_percent"],
                "platforms": {"windows": i["windows_available"], "mac": i["mac_available"], "linux": i["linux_available"]},
                "store_url": format!("https://store.steampowered.com/app/{}/", i["id"]),
            })
        })
        .collect();
    Ok(json!({"list": list, "count": rows.len(), "items": rows}))
}
