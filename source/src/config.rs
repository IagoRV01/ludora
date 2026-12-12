//! steamai settings, stored next to the executable in steamai-data/config.json.

use crate::files::data_dir;
use serde_json::{json, Value};

pub const KEYS: &[(&str, &str)] = &[
    ("webapi_key", "Your own Steam Web API key (https://steamcommunity.com/dev/apikey). Optional: enables the exact owned-games list."),
    ("country", "Store country code for prices, default US."),
    ("language", "Store language, default english."),
    ("allow_writes", "\"false\" turns every file-writing tool off (read-only mode). Default true."),
];

pub fn load() -> Value {
    std::fs::read(data_dir().join("config.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_else(|| json!({}))
}

pub fn set(key: &str, value: &str) -> Result<Value, String> {
    if !KEYS.iter().any(|(k, _)| *k == key) {
        return Err(format!("unknown setting '{key}'"));
    }
    let mut c = load();
    if value.is_empty() {
        c.as_object_mut().unwrap().remove(key);
    } else {
        c[key] = json!(value);
    }
    std::fs::create_dir_all(data_dir()).map_err(|e| e.to_string())?;
    std::fs::write(data_dir().join("config.json"), serde_json::to_vec_pretty(&c).unwrap()).map_err(|e| e.to_string())?;
    Ok(redacted(&c))
}

pub fn redacted(c: &Value) -> Value {
    let mut c = c.clone();
    if c.get("webapi_key").is_some() {
        c["webapi_key"] = json!("<set>");
    }
    c
}

pub fn get_str(key: &str, default: &str) -> String {
    load()[key].as_str().unwrap_or(default).to_string()
}

pub fn writes_allowed() -> bool {
    get_str("allow_writes", "true") != "false"
}
