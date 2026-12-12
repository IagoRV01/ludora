//! Model Context Protocol server over stdio (newline-delimited JSON-RPC 2.0).
//! Works with Claude Code/Desktop, Codex, Gemini CLI / Antigravity, Cursor, LM Studio,
//! Qwen-Agent, Open WebUI MCP bridges... anything that speaks MCP.

use crate::tools;
use serde_json::{json, Value};
use std::io::{BufRead, Write};

const INSTRUCTIONS: &str = "ludora exposes the games side of the user's local Steam client, and only that: library, store discovery, \
recommendations, launching and modding. Profile, friends, chat, support, market, wallet and account settings are deliberately out of scope. Start with status, then list_installed or list_library. \
Games can be referenced by app id or by name. When the user wants a mod for a game, call mod_guide first: it identifies the engine \
(local files + PCGamingWiki + Wikidata) and explains how mods are made for it, with tools, folders and anti-cheat warnings; \
files_* tools are sandboxed to the game's folders and every write is backed up (mod_backups / mod_restore undo it). \
For Counter-Strike 2 mods, always test through a test instance with the Ludora mod menu (test_instance_launch starts it; INS shows it). \
Never touch VAC/anti-cheat protected games for online play: test mods offline (-insecure, local servers). \
ludora never handles Steam passwords: if no account is signed in, ask the user to sign in in the Steam window.";

pub fn serve() {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(e) => {
                let r = json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": format!("parse error: {e}")}});
                let _ = writeln!(out, "{r}");
                let _ = out.flush();
                continue;
            }
        };
        let batch = msg.as_array().cloned();
        let replies: Vec<Value> = match batch {
            Some(items) => items.iter().filter_map(handle).collect(),
            None => handle(&msg).into_iter().collect(),
        };
        for r in replies {
            let _ = writeln!(out, "{r}");
        }
        let _ = out.flush();
    }
}

fn handle(msg: &Value) -> Option<Value> {
    let id = msg.get("id").cloned();
    let method = msg["method"].as_str().unwrap_or("");
    // notifications (no id) never get a reply
    let id = match id {
        Some(Value::Null) | None => {
            return None;
        }
        Some(i) => i,
    };
    let result = match method {
        "initialize" => {
            let pv = msg.pointer("/params/protocolVersion").and_then(|v| v.as_str()).unwrap_or("2025-06-18");
            Ok(json!({
                "protocolVersion": pv,
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {"name": "ludora", "title": "Ludora: game library for AI agents", "version": env!("CARGO_PKG_VERSION")},
                "instructions": INSTRUCTIONS,
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tools::catalogue().iter().map(|t| {
            let mut ann = json!({"title": t.name, "readOnlyHint": !t.writes && !matches!(t.name, "launch_game" | "stop_game" | "client_action" | "config_set" | "workshop_upload"), "openWorldHint": matches!(t.name, "store_search" | "store_details" | "store_browse" | "recommend_games" | "list_tags" | "workshop_items" | "workshop_upload")});
            if matches!(t.name, "stop_game" | "files_delete" | "mod_restore") { ann["destructiveHint"] = json!(true); }
            json!({"name": t.name, "description": t.description, "inputSchema": t.schema, "annotations": ann})
        }).collect::<Vec<_>>()})),
        "tools/call" => {
            let name = msg.pointer("/params/name").and_then(|v| v.as_str()).unwrap_or("");
            let args = msg.pointer("/params/arguments").cloned().unwrap_or(json!({}));
            let r = std::panic::catch_unwind(|| tools::call(name, &args)).unwrap_or_else(|_| Err("internal error (panic) while running the tool".into()));
            Ok(match r {
                Ok(v) => json!({"content": [{"type": "text", "text": serde_json::to_string_pretty(&v).unwrap()}], "structuredContent": v, "isError": false}),
                Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
            })
        }
        "resources/list" => Ok(json!({"resources": []})),
        "prompts/list" => Ok(json!({"prompts": []})),
        _ => Err(json!({"code": -32601, "message": format!("method not found: {method}")})),
    };
    Some(match result {
        Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
        Err(e) => json!({"jsonrpc": "2.0", "id": id, "error": e}),
    })
}
