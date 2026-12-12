//! Minimal local HTTP API (127.0.0.1 only) for agents without MCP support:
//!   GET  /tools                 -> catalogue with JSON schemas
//!   POST /call/<tool>  {args}   -> result JSON  (also GET /call/<tool>?k=v&k2=v2)
//!   GET  /                      -> short usage text

use crate::tools;
use serde_json::{json, Map, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};

pub fn serve(port: u16) -> std::io::Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    eprintln!("steamai HTTP API on http://127.0.0.1:{port}  (GET /tools, POST /call/<tool>)");
    for stream in listener.incoming().flatten() {
        std::thread::spawn(move || {
            let _ = handle(stream);
        });
    }
    Ok(())
}

fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                    out.push(v);
                    i += 2;
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn handle(mut stream: TcpStream) -> std::io::Result<()> {
    let mut r = BufReader::new(stream.try_clone()?);
    let mut first = String::new();
    r.read_line(&mut first)?;
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("/").to_string();
    let mut len = 0usize;
    let mut origin_ok = true;
    loop {
        let mut h = String::new();
        if r.read_line(&mut h)? == 0 || h == "\r\n" || h == "\n" {
            break;
        }
        let lower = h.to_lowercase();
        if let Some(v) = lower.strip_prefix("content-length:") {
            len = v.trim().parse().unwrap_or(0);
        }
        // refuse browser pages from other sites (DNS-rebinding / CSRF protection)
        if let Some(v) = lower.strip_prefix("origin:") {
            let v = v.trim();
            origin_ok = v.starts_with("http://127.0.0.1") || v.starts_with("http://localhost") || v == "null";
        }
    }
    let mut body = vec![0u8; len.min(64 * 1024 * 1024)];
    r.read_exact(&mut body)?;
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let (status, payload) = if !origin_ok {
        (403, json!({"error": "cross-origin requests are not allowed"}))
    } else if path == "/tools" {
        (200, json!(tools::catalogue().iter().map(|t| json!({"name": t.name, "description": t.description, "input_schema": t.schema})).collect::<Vec<_>>()))
    } else if let Some(name) = path.strip_prefix("/call/") {
        let mut args: Value = if body.is_empty() { json!({}) } else { serde_json::from_slice(&body).unwrap_or(json!({})) };
        if !query.is_empty() {
            if !args.is_object() {
                args = Value::Object(Map::new());
            }
            let m = args.as_object_mut().unwrap();
            for kv in query.split('&') {
                let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
                let v = url_decode(v);
                let val = v.parse::<i64>().map(Value::from).unwrap_or_else(|_| match v.as_str() {
                    "true" => json!(true),
                    "false" => json!(false),
                    _ => json!(v),
                });
                m.insert(url_decode(k), val);
            }
        }
        let _ = method;
        match tools::call(&url_decode(name), &args) {
            Ok(v) => (200, v),
            Err(e) => (400, json!({"error": e})),
        }
    } else {
        (200, json!({"service": "steamai", "usage": "GET /tools  |  POST /call/<tool> with JSON arguments  |  GET /call/<tool>?app=550"}))
    };
    let text = serde_json::to_string_pretty(&payload).unwrap();
    let reason = if status == 200 { "OK" } else if status == 403 { "Forbidden" } else { "Bad Request" };
    write!(stream, "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len())?;
    stream.flush()
}
