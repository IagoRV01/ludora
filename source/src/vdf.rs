//! Valve KeyValues ("VDF") parsing: the text format (libraryfolders.vdf, *.acf,
//! localconfig.vdf, gameinfo.txt) and the binary format used by appcache/appinfo.vdf.

use serde_json::{Map, Value};

/// A text KeyValues node. Duplicate keys are kept (gameinfo.txt relies on them).
#[derive(Debug, Clone)]
pub enum Kv {
    Str(String),
    Map(Vec<(String, Kv)>),
}

impl Kv {
    /// Case-insensitive child lookup (Valve files are inconsistent about case).
    pub fn get(&self, key: &str) -> Option<&Kv> {
        match self {
            Kv::Map(items) => items
                .iter()
                .rev()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn path(&self, keys: &[&str]) -> Option<&Kv> {
        let mut cur = self;
        for k in keys {
            cur = cur.get(k)?;
        }
        Some(cur)
    }
    pub fn str(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Kv::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Kv::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn u64(&self, key: &str) -> Option<u64> {
        self.str(key)?.trim().parse().ok()
    }
    pub fn entries(&self) -> &[(String, Kv)] {
        match self {
            Kv::Map(items) => items,
            _ => &[],
        }
    }
    #[allow(dead_code)]
    pub fn to_json(&self) -> Value {
        match self {
            Kv::Str(s) => Value::String(s.clone()),
            Kv::Map(items) => {
                let mut m = Map::new();
                for (k, v) in items {
                    m.insert(k.clone(), v.to_json());
                }
                Value::Object(m)
            }
        }
    }
}

struct Lexer<'a> {
    s: &'a [u8],
    i: usize,
}

enum Tok {
    Str(String),
    Open,
    Close,
}

impl<'a> Lexer<'a> {
    fn next(&mut self) -> Option<Tok> {
        loop {
            while self.i < self.s.len() && (self.s[self.i] as char).is_ascii_whitespace() {
                self.i += 1;
            }
            if self.i >= self.s.len() {
                return None;
            }
            let c = self.s[self.i];
            if c == b'/' && self.s.get(self.i + 1) == Some(&b'/') {
                while self.i < self.s.len() && self.s[self.i] != b'\n' {
                    self.i += 1;
                }
                continue;
            }
            if c == b'[' {
                // platform conditional like [$WIN32] - skipped
                while self.i < self.s.len() && self.s[self.i] != b']' {
                    self.i += 1;
                }
                self.i += 1;
                continue;
            }
            if c == b'{' {
                self.i += 1;
                return Some(Tok::Open);
            }
            if c == b'}' {
                self.i += 1;
                return Some(Tok::Close);
            }
            if c == b'"' {
                self.i += 1;
                let mut out = Vec::new();
                while self.i < self.s.len() && self.s[self.i] != b'"' {
                    let b = self.s[self.i];
                    if b == b'\\' && self.i + 1 < self.s.len() {
                        let n = self.s[self.i + 1];
                        match n {
                            b'\\' => out.push(b'\\'),
                            b'"' => out.push(b'"'),
                            b'n' => out.push(b'\n'),
                            b't' => out.push(b'\t'),
                            _ => {
                                out.push(b'\\');
                                out.push(n);
                            }
                        }
                        self.i += 2;
                        continue;
                    }
                    out.push(b);
                    self.i += 1;
                }
                self.i += 1;
                return Some(Tok::Str(String::from_utf8_lossy(&out).into_owned()));
            }
            let start = self.i;
            while self.i < self.s.len() {
                let b = self.s[self.i];
                if (b as char).is_ascii_whitespace() || b == b'{' || b == b'}' || b == b'"' {
                    break;
                }
                self.i += 1;
            }
            return Some(Tok::Str(
                String::from_utf8_lossy(&self.s[start..self.i]).into_owned(),
            ));
        }
    }
}

fn parse_map(lx: &mut Lexer, top: bool) -> Vec<(String, Kv)> {
    let mut items = Vec::new();
    loop {
        let key = match lx.next() {
            Some(Tok::Str(k)) => k,
            Some(Tok::Close) => {
                if top {
                    continue;
                }
                return items;
            }
            Some(Tok::Open) => {
                // stray block, parse and drop
                parse_map(lx, false);
                continue;
            }
            None => return items,
        };
        match lx.next() {
            Some(Tok::Str(v)) => items.push((key, Kv::Str(v))),
            Some(Tok::Open) => items.push((key, Kv::Map(parse_map(lx, false)))),
            Some(Tok::Close) => {
                items.push((key, Kv::Str(String::new())));
                if !top {
                    return items;
                }
            }
            None => {
                items.push((key, Kv::Str(String::new())));
                return items;
            }
        }
    }
}

/// Parse a text VDF document. The root is a map holding the top-level key(s).
pub fn parse(text: &str) -> Kv {
    let text = text.trim_start_matches('\u{feff}');
    let mut lx = Lexer { s: text.as_bytes(), i: 0 };
    Kv::Map(parse_map(&mut lx, true))
}

pub fn parse_file(path: &std::path::Path) -> Option<Kv> {
    let bytes = std::fs::read(path).ok()?;
    Some(parse(&String::from_utf8_lossy(&bytes)))
}

/// Serialize a Kv tree back to text (used when editing launch options etc.).
#[allow(dead_code)]
pub fn write(kv: &Kv) -> String {
    fn esc(s: &str) -> String {
        s.replace('\\', "\\\\").replace('"', "\\\"")
    }
    fn rec(items: &[(String, Kv)], depth: usize, out: &mut String) {
        let ind = "\t".repeat(depth);
        for (k, v) in items {
            match v {
                Kv::Str(s) => out.push_str(&format!("{ind}\"{}\"\t\t\"{}\"\n", esc(k), esc(s))),
                Kv::Map(m) => {
                    out.push_str(&format!("{ind}\"{}\"\n{ind}{{\n", esc(k)));
                    rec(m, depth + 1, out);
                    out.push_str(&format!("{ind}}}\n"));
                }
            }
        }
    }
    let mut out = String::new();
    rec(kv.entries(), 0, &mut out);
    out
}

// ---------------------------------------------------------------- binary VDF

pub struct BinReader<'a> {
    pub d: &'a [u8],
    pub i: usize,
}

impl<'a> BinReader<'a> {
    pub fn u8(&mut self) -> Option<u8> {
        let v = *self.d.get(self.i)?;
        self.i += 1;
        Some(v)
    }
    pub fn u16(&mut self) -> Option<u16> {
        let b = self.d.get(self.i..self.i + 2)?;
        self.i += 2;
        Some(u16::from_le_bytes([b[0], b[1]]))
    }
    pub fn u32(&mut self) -> Option<u32> {
        let b = self.d.get(self.i..self.i + 4)?;
        self.i += 4;
        Some(u32::from_le_bytes(b.try_into().ok()?))
    }
    pub fn u64(&mut self) -> Option<u64> {
        let b = self.d.get(self.i..self.i + 8)?;
        self.i += 8;
        Some(u64::from_le_bytes(b.try_into().ok()?))
    }
    pub fn cstr(&mut self) -> Option<String> {
        let rest = self.d.get(self.i..)?;
        let n = rest.iter().position(|&b| b == 0)?;
        let s = String::from_utf8_lossy(&rest[..n]).into_owned();
        self.i += n + 1;
        Some(s)
    }
    pub fn skip(&mut self, n: usize) {
        self.i += n;
    }
}

/// Parse a binary KeyValues map. `strings` is the appinfo v29 key table (None for
/// older formats where keys are inline C strings).
pub fn parse_binary(r: &mut BinReader, strings: Option<&[String]>) -> Option<Value> {
    let mut m = Map::new();
    loop {
        let t = r.u8()?;
        if t == 0x08 {
            return Some(Value::Object(m));
        }
        let key = match strings {
            Some(tab) => tab.get(r.u32()? as usize).cloned().unwrap_or_default(),
            None => r.cstr()?,
        };
        let v = match t {
            0x00 => parse_binary(r, strings)?,
            0x01 => Value::String(r.cstr()?),
            0x02 => Value::from(r.u32()? as i32),
            0x03 => Value::from(f32::from_bits(r.u32()?) as f64),
            0x04 | 0x06 => Value::from(r.u32()?),
            0x07 => Value::from(r.u64()?),
            0x0A => Value::from(r.u64()? as i64),
            0x05 => {
                // wide string: utf16 null-terminated
                let mut units = Vec::new();
                loop {
                    let u = r.u16()?;
                    if u == 0 {
                        break;
                    }
                    units.push(u);
                }
                Value::String(String::from_utf16_lossy(&units))
            }
            _ => return None,
        };
        m.insert(key, v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn text_roundtrip() {
        let kv = parse("\"a\" { \"b\" \"1\" // c\n \"C\" { \"d\" \"x\\\"y\" } }");
        assert_eq!(kv.path(&["a", "b"]).and_then(|v| v.as_str()), Some("1"));
        assert_eq!(kv.path(&["A", "c"]).and_then(|v| v.str("d")), Some("x\"y"));
        let again = parse(&write(&kv));
        assert_eq!(again.path(&["a", "c", "d"]).and_then(|v| v.as_str()), Some("x\"y"));
    }
}
