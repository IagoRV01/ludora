//! ludora - Ludora: game library tools for AI agents.
//!
//!   ludora mcp                      MCP server on stdio (for Claude, Codex, Gemini/Antigravity, Qwen...)
//!   ludora serve [--port 8787]      local HTTP API
//!   ludora tools                    tool catalogue (JSON schemas)
//!   ludora <tool> [app] [k=v ...]   run one tool, JSON on stdout
//!   ludora call <tool> '<json>'     run one tool with JSON arguments

mod actions;
mod config;
mod engine;
mod files;
mod http;
mod instances;
mod kb;
mod mcp;
mod online;
mod overlay;
mod recommend;
mod steam;
mod store;
mod tools;
mod vconsole;
mod vdf;
mod vpk;
mod workshop;

use serde_json::{json, Map, Value};

const ALIASES: &[(&str, &str)] = &[
    ("recommend", "recommend_games"),
    ("guide", "mod_guide"),
    ("instance", "test_instance_create"),
    ("instances", "test_instance_list"),
    ("upload", "workshop_upload"),
    ("uploads", "workshop_my_uploads"),
    ("modguide", "mod_guide"),
    ("engine", "engine_guide"),
    ("browse", "store_browse"),
    ("games", "list_installed"),
    ("installed", "list_installed"),
    ("library", "list_library"),
    ("info", "game_info"),
    ("launch", "launch_game"),
    ("play", "launch_game"),
    ("stop", "stop_game"),
    ("search", "store_search"),
    ("logs", "game_logs"),
    ("console", "game_console"),
    ("workshop", "workshop_items"),
    ("ls", "files_list"),
    ("cat", "files_read"),
    ("grep", "files_search"),
];

fn usage() -> String {
    let mut s = String::from(
        "ludora - Ludora: game library tools for AI agents\n\n\
         USAGE\n  ludora mcp                       run as an MCP server on stdio\n  \
         ludora serve [--port 8787]       local HTTP API on 127.0.0.1\n  \
         ludora tools                     print the tool catalogue (JSON)\n  \
         ludora <tool> [app] [key=value]  run a tool (first bare word = app id or name)\n  \
         ludora call <tool> '<json>'      run a tool with JSON arguments\n\nEXAMPLES\n  \
         ludora status\n  ludora games\n  ludora info \"left 4 dead 2\"\n  \
         ludora launch 550 args=\"-console -novid\" dry_run=true\n  \
         ludora vpk_list 550 vpk=left4dead2/pak01_dir.vpk filter=scripts/vscripts/*.nut\n\nTOOLS\n",
    );
    for t in tools::catalogue() {
        s.push_str(&format!("  {:<20} {}\n", t.name, t.description.split(". ").next().unwrap_or("")));
    }
    s.push_str("\nALIASES\n  ");
    s.push_str(&ALIASES.iter().map(|(a, b)| format!("{a}={b}")).collect::<Vec<_>>().join("  "));
    s.push('\n');
    s
}

fn parse_value(v: &str) -> Value {
    if v == "true" || v == "false" {
        return json!(v == "true");
    }
    if let Ok(n) = v.parse::<i64>() {
        return json!(n);
    }
    if (v.starts_with('[') || v.starts_with('{')) && serde_json::from_str::<Value>(v).is_ok() {
        return serde_json::from_str(v).unwrap();
    }
    json!(v)
}

/// Print JSON; a closed pipe (`| head`) is not an error.
fn out(v: &Value) {
    use std::io::Write;
    let mut o = std::io::stdout().lock();
    let _ = writeln!(o, "{}", serde_json::to_string_pretty(v).unwrap());
    let _ = o.flush();
}

fn emit(r: Result<Value, String>) -> i32 {
    match r {
        Ok(v) => {
            out(&v);
            0
        }
        Err(e) => {
            out(&json!({"error": e}));
            1
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(|s| s.as_str()) {
        None | Some("-h") | Some("--help") | Some("help") => {
            print!("{}", usage());
            0
        }
        Some("-V") | Some("--version") => {
            println!("ludora {}", env!("CARGO_PKG_VERSION"));
            0
        }
        Some("__workshop_worker") => {
            // internal: one Steamworks session with SteamAppId set by the parent (see workshop.rs)
            println!("{}", serde_json::to_string(&workshop::worker(args.get(1).map(|s| s.as_str()).unwrap_or(""))).unwrap());
            0
        }
        Some("__procs_debug") => {
            // internal: what the process scan sees (name, cmd[0], env SteamAppId) for .exe processes
            actions::debug_procs();
            0
        }
        Some("__overlay_watch") => {
            // internal: restore an overlay instance once the game has closed (see overlay.rs)
            let appid = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(0);
            overlay::watch(appid, args.get(2).map(|s| s.as_str()).unwrap_or("test"))
        }
        Some("mcp") => {
            mcp::serve();
            0
        }
        Some("serve") => {
            let port = args.iter().position(|a| a == "--port").and_then(|i| args.get(i + 1)).and_then(|p| p.parse().ok()).unwrap_or(8787);
            match http::serve(port) {
                Ok(()) => 0,
                Err(e) => {
                    eprintln!("cannot listen on 127.0.0.1:{port}: {e}");
                    1
                }
            }
        }
        Some("tools") => emit(Ok(json!(tools::catalogue().iter().map(|t| json!({"name": t.name, "description": t.description, "input_schema": t.schema, "writes": t.writes})).collect::<Vec<_>>()))),
        Some("call") => {
            let name = args.get(1).cloned().unwrap_or_default();
            let a = args.get(2).map(|s| serde_json::from_str(s).map_err(|e| format!("arguments are not valid JSON: {e}")));
            match a {
                Some(Err(e)) => emit(Err(e)),
                Some(Ok(v)) => emit(tools::call(&name, &v)),
                None => emit(tools::call(&name, &json!({}))),
            }
        }
        Some(cmd) => {
            let name = ALIASES.iter().find(|(a, _)| *a == cmd).map(|(_, t)| t.to_string()).unwrap_or_else(|| cmd.to_string());
            let cat = tools::catalogue();
            let Some(tool) = cat.iter().find(|t| t.name == name) else {
                eprint!("{}", usage());
                std::process::exit(2);
            };
            let props = tool.schema["properties"].as_object().cloned().unwrap_or_default();
            let mut m = Map::new();
            let mut positional = Vec::new();
            for a in &args[1..] {
                if a.starts_with('{') {
                    if let Ok(Value::Object(o)) = serde_json::from_str::<Value>(a) {
                        m.extend(o);
                        continue;
                    }
                }
                match a.split_once('=') {
                    Some((k, v)) if props.contains_key(k) => {
                        m.insert(k.to_string(), parse_value(v));
                    }
                    _ => positional.push(a.clone()),
                }
            }
            // bare words fill the first required/likely parameters in order
            let order = ["app", "weapon", "action", "term", "path", "regex", "vpk", "key", "value"];
            let free: Vec<&str> = order.iter().copied().filter(|k| props.contains_key(*k) && !m.contains_key(*k)).collect();
            let mut slots = free.into_iter();
            for p in positional {
                match slots.next() {
                    Some(k) => {
                        m.insert(k.to_string(), parse_value(&p));
                    }
                    None => {
                        eprintln!("unexpected argument '{p}'");
                        std::process::exit(2);
                    }
                }
            }
            emit(tools::call(&name, &Value::Object(m)))
        }
    };
    std::process::exit(code);
}
