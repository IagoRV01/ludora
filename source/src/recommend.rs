//! Game recommendations from the user's own library: a weighted store-tag profile
//! (tags from the local appinfo cache, weighted by playtime) is matched against
//! store search results, and games the user already owns are skipped.

use crate::steam::{self, Res};
use crate::store;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;

fn store_tags(info: Option<&Value>) -> Vec<u64> {
    let Some(m) = info.and_then(|i| i.pointer("/common/store_tags")).and_then(|t| t.as_object()) else { return vec![] };
    let mut v: Vec<(usize, u64)> = m
        .iter()
        .filter_map(|(k, val)| Some((k.parse().ok()?, val.as_u64().or_else(|| val.as_str().and_then(|s| s.parse().ok()))?)))
        .collect();
    v.sort();
    v.into_iter().map(|(_, t)| t).collect()
}

// Tags that describe nearly everything and make poor recommendation signals.
const GENERIC: &[u64] = &[492, 4182, 3859, 597, 21, 19, 113]; // Indie, Singleplayer, Multiplayer, Casual, Adventure, Action, Free to Play

pub struct Req<'a> {
    pub based_on: Option<u32>,
    pub tags: Vec<String>,
    pub count: usize,
    pub max_price: Option<u64>,
    pub include_owned: bool,
    pub cc: &'a str,
    pub lang: &'a str,
}

pub fn recommend(root: &Path, req: Req) -> Res<Value> {
    let acc = steam::current_account(root);
    let owned: HashSet<u32> = acc
        .map(|a| steam::library_cache_appids(root, a).into_iter().collect())
        .unwrap_or_default();
    let installed: HashSet<u32> = steam::installed_apps(root).iter().map(|a| a.appid).collect();
    let local = acc.map(|a| steam::localconfig_apps(root, a)).unwrap_or_default();
    let all_tags = store::popular_tags()?;

    // 1. tag profile
    let mut profile: HashMap<u64, f64> = HashMap::new();
    let mut basis: Vec<String> = Vec::new();
    if !req.tags.is_empty() {
        let (ids, unknown) = store::tag_ids_from_names(&req.tags)?;
        if ids.is_empty() {
            return Err(format!("unknown tags: {}", unknown.join(", ")));
        }
        for (i, t) in ids.iter().enumerate() {
            profile.insert(*t, 10.0 - i as f64);
        }
        basis.push(format!("requested tags: {}", req.tags.join(", ")));
    } else {
        steam::with_appinfo(root, |m| {
            let sources: Vec<(u32, f64)> = match req.based_on {
                Some(id) => vec![(id, 1.0)],
                None => {
                    let mut v: Vec<(u32, f64)> = owned
                        .iter()
                        .chain(installed.iter())
                        .collect::<HashSet<_>>()
                        .into_iter()
                        .filter_map(|id| {
                            let pt = local.get(id).and_then(|l| l.u64("Playtime")).unwrap_or(0);
                            let is_game = steam::app_type(m.get(id)).map(|t| t == "game").unwrap_or(false);
                            (pt >= 60 && is_game).then_some((*id, (1.0 + pt as f64 / 60.0).ln()))
                        })
                        .collect();
                    v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
                    v.truncate(40);
                    v
                }
            };
            for (id, w) in &sources {
                let tags = store_tags(m.get(id));
                for (i, t) in tags.iter().take(10).enumerate() {
                    let gen = if GENERIC.contains(t) { 0.2 } else { 1.0 };
                    *profile.entry(*t).or_default() += w * gen / (1.0 + i as f64 * 0.25);
                }
            }
            let names: Vec<String> = sources.iter().take(8).filter_map(|(id, _)| steam::app_name_from_info(m.get(id))).collect();
            basis.push(match req.based_on {
                Some(_) => format!("similar to {}", names.join(", ")),
                None => format!("your most played games: {}", names.join(", ")),
            });
        });
    }
    if profile.is_empty() {
        return Err("no tag data to build recommendations from (play some games or pass tags / based_on)".into());
    }
    let mut top: Vec<(u64, f64)> = profile.into_iter().collect();
    top.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
    let top: Vec<(u64, f64)> = top.into_iter().take(6).collect();
    let weight: HashMap<u64, f64> = top.iter().cloned().collect();

    // 2. candidate queries: tag pairs from the top of the profile, plus the top tag alone
    let mut queries: Vec<Vec<u64>> = Vec::new();
    let ids: Vec<u64> = top.iter().map(|(t, _)| *t).collect();
    for i in 0..ids.len().min(4) {
        for j in i + 1..ids.len().min(4) {
            queries.push(vec![ids[i], ids[j]]);
        }
    }
    queries.push(vec![ids[0]]);

    let mut cands: HashMap<u64, (Value, f64, HashSet<u64>)> = HashMap::new();
    let mut errors = Vec::new();
    for q in queries.iter().take(7) {
        match store::search_tags(q, None, "reviews", req.max_price, 50, req.cc, req.lang) {
            Ok((_, rows)) => {
                for (rank, r) in rows.into_iter().enumerate() {
                    let id = r["appid"].as_u64().unwrap_or(0);
                    if id == 0 || (!req.include_owned && (owned.contains(&(id as u32)) || installed.contains(&(id as u32)))) {
                        continue;
                    }
                    let row_tags: Vec<u64> = r["_tags"].as_array().map(|a| a.iter().filter_map(|x| x.as_u64()).collect()).unwrap_or_default();
                    let tag_score: f64 = row_tags.iter().map(|t| weight.get(t).copied().unwrap_or(0.0)).sum::<f64>().max(q.iter().map(|t| weight[t]).sum());
                    let rev = r["reviews"]["positive_percent"].as_u64().unwrap_or(0) as f64 / 100.0;
                    let n = r["reviews"]["count"].as_u64().unwrap_or(0) as f64;
                    if rev < 0.7 || n < 200.0 {
                        continue; // too few or too negative reviews to recommend
                    }
                    let score = tag_score * rev * rev * (n + 10.0).log10() / (1.0 + rank as f64 * 0.01);
                    let e = cands.entry(id).or_insert((r.clone(), 0.0, HashSet::new()));
                    e.1 = e.1.max(score) + score * 0.15;
                    e.2.extend(row_tags.iter().filter(|t| weight.contains_key(*t)));
                    e.2.extend(q.iter());
                }
            }
            Err(e) => errors.push(e),
        }
    }
    if cands.is_empty() && !errors.is_empty() {
        return Err(format!("store search failed: {}", errors[0]));
    }
    let mut list: Vec<(Value, f64, HashSet<u64>)> = cands.into_values().collect();
    list.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
    let out: Vec<Value> = list
        .into_iter()
        .take(req.count)
        .map(|(mut r, score, tags)| {
            r.as_object_mut().unwrap().remove("_tags");
            let mut why: Vec<&(u64, f64)> = top.iter().filter(|(t, _)| tags.contains(t)).collect();
            why.truncate(4);
            r["matches"] = json!(why.iter().map(|(t, _)| store::tag_name(&all_tags, *t)).collect::<Vec<_>>());
            r["score"] = json!((score * 10.0).round() / 10.0);
            r
        })
        .collect();
    Ok(json!({
        "basis": basis,
        "taste_profile": top.iter().map(|(t, w)| json!({"tag": store::tag_name(&all_tags, *t), "weight": (w * 10.0).round() / 10.0})).collect::<Vec<_>>(),
        "excluded_owned": !req.include_owned,
        "count": out.len(),
        "recommendations": out,
    }))
}
