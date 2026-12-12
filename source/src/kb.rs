//! Built-in modding knowledge base (source/data/engines.json, compiled into the exe).

use serde_json::Value;
use std::sync::OnceLock;

static KB: OnceLock<Value> = OnceLock::new();

pub fn kb() -> &'static Value {
    KB.get_or_init(|| serde_json::from_str(include_str!("../data/engines.json")).expect("engines.json is valid JSON"))
}

pub fn engines() -> &'static [Value] {
    kb()["engines"].as_array().map(|v| v.as_slice()).unwrap_or(&[])
}

pub fn by_id(id: &str) -> Option<&'static Value> {
    engines().iter().find(|e| e["id"].as_str() == Some(id))
}

/// Map a local detection result (engine::detect) to a KB entry.
pub fn by_local(detect: &Value) -> Option<&'static Value> {
    let eng = detect["engine"].as_str()?;
    let key = if eng == "unity" { format!("unity:{}", detect["scripting_backend"].as_str().unwrap_or("mono")) } else { eng.to_string() };
    engines().iter().find(|e| e["local_ids"].as_array().map(|ids| ids.iter().any(|i| i.as_str() == Some(key.as_str()))).unwrap_or(false))
}

fn norm(s: &str) -> String {
    s.to_lowercase().replace(['\u{2019}', '’'], "'").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Map an engine name from PCGamingWiki / Wikidata / the user to a KB entry
/// (id match, else the longest alias the name starts with or equals).
pub fn by_name(name: &str) -> Option<&'static Value> {
    let n = norm(name);
    if let Some(e) = by_id(&n) {
        return Some(e);
    }
    let mut best: Option<(&Value, usize)> = None;
    for e in engines() {
        let mut cands: Vec<String> = e["aliases"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(norm)).collect()).unwrap_or_default();
        cands.push(norm(e["name"].as_str().unwrap_or("")));
        for a in cands {
            if a.is_empty() {
                continue;
            }
            let hit = n == a || n.starts_with(&format!("{a} ")) || n.starts_with(&format!("{a}-")) || (a.len() > 4 && n.contains(&a));
            if hit && best.map(|(_, l)| a.len() > l).unwrap_or(true) {
                best = Some((e, a.len()));
            }
        }
    }
    best.map(|(e, _)| e)
}

pub fn game_notes(appid: u32) -> Option<&'static Value> {
    kb()["games"].get(appid.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matching() {
        assert_eq!(by_name("Rockstar Advanced Game Engine").unwrap()["id"], "rage");
        assert_eq!(by_name("RAGE").unwrap()["id"], "rage");
        assert_eq!(by_name("Source 2").unwrap()["id"], "source2");
        assert_eq!(by_name("Source").unwrap()["id"], "source");
        assert_eq!(by_name("Unreal Engine 4").unwrap()["id"], "unreal4");
        assert_eq!(by_name("Unreal Engine 3").unwrap()["id"], "unreal3");
        assert_eq!(by_name("Creation Engine 2").unwrap()["id"], "creation");
        assert_eq!(by_name("id Tech 7").unwrap()["id"], "idtech");
        assert_eq!(by_name("Frostbite 3").unwrap()["id"], "frostbite");
        assert!(by_name("Euphoria").is_none());
    }
}
