//! Valve VPK archives (v1 and v2): list, extract and pack (single-file v1, the
//! format Left 4 Dead / Portal 2 / Garry's Mod addons use).

use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const SIG: u32 = 0x55aa1234;

#[derive(Debug, Clone)]
pub struct Entry {
    pub path: String,
    #[allow(dead_code)]
    pub crc: u32,
    pub preload: Vec<u8>,
    pub archive: u16,
    pub offset: u32,
    pub length: u32,
}

impl Entry {
    pub fn size(&self) -> u64 {
        self.preload.len() as u64 + self.length as u64
    }
}

pub struct Vpk {
    pub dir_path: PathBuf,
    pub version: u32,
    pub data_base: u64, // where archive 0x7fff data starts in the _dir file
    pub entries: Vec<Entry>,
}

fn cstr(d: &[u8], i: &mut usize) -> Result<String, String> {
    let rest = d.get(*i..).ok_or("vpk tree truncated")?;
    let n = rest.iter().position(|&b| b == 0).ok_or("vpk tree truncated")?;
    let s = String::from_utf8_lossy(&rest[..n]).into_owned();
    *i += n + 1;
    Ok(s)
}

impl Vpk {
    pub fn open(path: &Path) -> Result<Vpk, String> {
        let mut f = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut hdr = [0u8; 28];
        let n = f.read(&mut hdr).map_err(|e| e.to_string())?;
        if n >= 4 && &hdr[0..4] == b"GMAD" {
            return Self::open_gma(path);
        }
        let u = |o: usize| u32::from_le_bytes(hdr[o..o + 4].try_into().unwrap());
        if n < 12 || u(0) != SIG {
            return Err(format!("{} is not a VPK directory file (for multi-part VPKs open the *_dir.vpk)", path.display()));
        }
        let version = u(4);
        let tree_size = u(8) as usize;
        let header_size = match version {
            1 => 12,
            2 => 28,
            v => return Err(format!("unsupported VPK version {v}")),
        };
        f.seek(SeekFrom::Start(header_size as u64)).map_err(|e| e.to_string())?;
        let mut tree = vec![0u8; tree_size];
        f.read_exact(&mut tree).map_err(|e| format!("vpk tree: {e}"))?;
        let mut entries = Vec::new();
        let mut i = 0usize;
        loop {
            let ext = cstr(&tree, &mut i)?;
            if ext.is_empty() {
                break;
            }
            loop {
                let dir = cstr(&tree, &mut i)?;
                if dir.is_empty() {
                    break;
                }
                loop {
                    let name = cstr(&tree, &mut i)?;
                    if name.is_empty() {
                        break;
                    }
                    let b = tree.get(i..i + 18).ok_or("vpk entry truncated")?;
                    let crc = u32::from_le_bytes(b[0..4].try_into().unwrap());
                    let preload_n = u16::from_le_bytes([b[4], b[5]]) as usize;
                    let archive = u16::from_le_bytes([b[6], b[7]]);
                    let offset = u32::from_le_bytes(b[8..12].try_into().unwrap());
                    let length = u32::from_le_bytes(b[12..16].try_into().unwrap());
                    i += 18;
                    let preload = tree.get(i..i + preload_n).ok_or("vpk preload truncated")?.to_vec();
                    i += preload_n;
                    let mut full = String::new();
                    if dir != " " {
                        full.push_str(&dir);
                        full.push('/');
                    }
                    full.push_str(&name);
                    if ext != " " {
                        full.push('.');
                        full.push_str(&ext);
                    }
                    entries.push(Entry { path: full, crc, preload, archive, offset, length });
                }
            }
        }
        entries.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(Vpk { dir_path: path.to_path_buf(), version, data_base: (header_size + tree_size) as u64, entries })
    }

    /// Garry's Mod addon (.gma): header, file table, then file data back to back.
    /// Entries use archive 0xfffe with absolute offsets into the .gma.
    fn open_gma(path: &Path) -> Result<Vpk, String> {
        let d = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut i = 5usize; // "GMAD" + version
        i += 16; // steamid + timestamp
        if d.get(4).copied().unwrap_or(0) > 1 {
            while cstr(&d, &mut i)? != "" {} // required content list
        }
        let name = cstr(&d, &mut i)?;
        let _desc = cstr(&d, &mut i)?;
        let _author = cstr(&d, &mut i)?;
        i += 4; // addon version
        let mut table = Vec::new();
        loop {
            let num = u32::from_le_bytes(d.get(i..i + 4).ok_or("gma truncated")?.try_into().unwrap());
            i += 4;
            if num == 0 {
                break;
            }
            let fname = cstr(&d, &mut i)?;
            let size = u64::from_le_bytes(d.get(i..i + 8).ok_or("gma truncated")?.try_into().unwrap());
            let crc = u32::from_le_bytes(d.get(i + 8..i + 12).ok_or("gma truncated")?.try_into().unwrap());
            i += 12;
            table.push((fname, size, crc));
        }
        let mut off = i as u64;
        let mut entries = Vec::new();
        for (fname, size, crc) in table {
            entries.push(Entry { path: fname.to_lowercase(), crc, preload: Vec::new(), archive: 0xfffe, offset: off as u32, length: size as u32 });
            off += size;
        }
        let _ = name;
        entries.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(Vpk { dir_path: path.to_path_buf(), version: 0, data_base: 0, entries })
    }

    fn archive_path(&self, idx: u16) -> PathBuf {
        if idx == 0x7fff || idx == 0xfffe {
            return self.dir_path.clone();
        }
        let name = self.dir_path.file_name().unwrap().to_string_lossy().to_string();
        let base = name.strip_suffix("_dir.vpk").unwrap_or(name.trim_end_matches(".vpk"));
        self.dir_path.with_file_name(format!("{base}_{idx:03}.vpk"))
    }

    pub fn read(&self, e: &Entry) -> Result<Vec<u8>, String> {
        let mut out = e.preload.clone();
        if e.length > 0 {
            let p = self.archive_path(e.archive);
            let mut f = File::open(&p).map_err(|er| format!("{}: {er}", p.display()))?;
            let off = if e.archive == 0x7fff { self.data_base + e.offset as u64 } else { e.offset as u64 }; // 0xfffe (gma): absolute
            f.seek(SeekFrom::Start(off)).map_err(|er| er.to_string())?;
            let mut buf = vec![0u8; e.length as usize];
            f.read_exact(&mut buf).map_err(|er| er.to_string())?;
            out.extend_from_slice(&buf);
        }
        Ok(out)
    }

    pub fn find(&self, path: &str) -> Option<&Entry> {
        let p = path.replace('\\', "/").to_lowercase();
        self.entries.iter().find(|e| e.path.to_lowercase() == p)
    }
}

/// Simple glob: `*` any run (also across `/`), `?` one char. Case-insensitive.
pub fn glob_match(pat: &str, s: &str) -> bool {
    let p: Vec<char> = pat.to_lowercase().chars().collect();
    let t: Vec<char> = s.to_lowercase().chars().collect();
    let (mut pi, mut ti, mut star, mut mark) = (0usize, 0usize, None::<usize>, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(sp) = star {
            pi = sp + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

pub fn matches(filter: Option<&str>, path: &str) -> bool {
    match filter {
        None | Some("") => true,
        Some(f) if f.contains('*') || f.contains('?') => glob_match(f, path),
        Some(f) => path.to_lowercase().contains(&f.to_lowercase()),
    }
}

pub fn list(vpk: &Vpk, filter: Option<&str>, offset: usize, limit: usize) -> Value {
    let hits: Vec<&Entry> = vpk.entries.iter().filter(|e| matches(filter, &e.path)).collect();
    let mut ext_counts: BTreeMap<String, usize> = BTreeMap::new();
    for e in &hits {
        let ext = e.path.rsplit('.').next().unwrap_or("").to_lowercase();
        *ext_counts.entry(ext).or_default() += 1;
    }
    json!({
        "vpk": vpk.dir_path,
        "format": if vpk.version == 0 { "gma".to_string() } else { format!("vpk v{}", vpk.version) },
        "total_entries": vpk.entries.len(),
        "matching": hits.len(),
        "by_extension": ext_counts,
        "offset": offset,
        "files": hits.iter().skip(offset).take(limit).map(|e| json!({"path": e.path, "size": e.size()})).collect::<Vec<_>>(),
        "truncated": hits.len() > offset + limit,
    })
}

/// Pack every file under `src` into a single-file VPK v1 at `out`.
pub fn pack(src: &Path, out: &Path) -> Result<Value, String> {
    if !src.is_dir() {
        return Err(format!("{} is not a folder", src.display()));
    }
    // ext -> dir -> [(name, abs)]
    let mut tree: BTreeMap<String, BTreeMap<String, Vec<(String, PathBuf)>>> = BTreeMap::new();
    let mut count = 0usize;
    for e in walkdir::WalkDir::new(src).into_iter().flatten() {
        if !e.file_type().is_file() {
            continue;
        }
        let rel = e.path().strip_prefix(src).unwrap().to_string_lossy().replace('\\', "/").to_lowercase();
        let (dir, file) = match rel.rfind('/') {
            Some(i) => (rel[..i].to_string(), rel[i + 1..].to_string()),
            None => (" ".to_string(), rel.clone()),
        };
        let (name, ext) = match file.rfind('.') {
            Some(i) if i > 0 => (file[..i].to_string(), file[i + 1..].to_string()),
            _ => (file.clone(), " ".to_string()),
        };
        tree.entry(ext).or_default().entry(dir).or_default().push((name, e.path().to_path_buf()));
        count += 1;
    }
    if count == 0 {
        return Err("source folder is empty".into());
    }
    let mut tree_bytes = Vec::new();
    let mut data = Vec::new();
    for (ext, dirs) in &tree {
        tree_bytes.extend_from_slice(ext.as_bytes());
        tree_bytes.push(0);
        for (dir, files) in dirs {
            tree_bytes.extend_from_slice(dir.as_bytes());
            tree_bytes.push(0);
            for (name, abs) in files {
                let bytes = std::fs::read(abs).map_err(|e| format!("{}: {e}", abs.display()))?;
                tree_bytes.extend_from_slice(name.as_bytes());
                tree_bytes.push(0);
                tree_bytes.extend_from_slice(&crc32fast::hash(&bytes).to_le_bytes());
                tree_bytes.extend_from_slice(&0u16.to_le_bytes()); // preload
                tree_bytes.extend_from_slice(&0x7fffu16.to_le_bytes()); // in dir file
                tree_bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
                tree_bytes.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
                tree_bytes.extend_from_slice(&0xffffu16.to_le_bytes());
                data.extend_from_slice(&bytes);
            }
            tree_bytes.push(0);
        }
        tree_bytes.push(0);
    }
    tree_bytes.push(0);
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut f = File::create(out).map_err(|e| format!("{}: {e}", out.display()))?;
    f.write_all(&SIG.to_le_bytes()).unwrap();
    f.write_all(&1u32.to_le_bytes()).unwrap();
    f.write_all(&(tree_bytes.len() as u32).to_le_bytes()).unwrap();
    f.write_all(&tree_bytes).map_err(|e| e.to_string())?;
    f.write_all(&data).map_err(|e| e.to_string())?;
    Ok(json!({"vpk": out, "files": count, "size_bytes": 12 + tree_bytes.len() + data.len()}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pack_roundtrip() {
        let tmp = std::env::temp_dir().join(format!("steamai_vpk_test_{}", std::process::id()));
        let src = tmp.join("src");
        std::fs::create_dir_all(src.join("scripts/vscripts")).unwrap();
        std::fs::write(src.join("addoninfo.txt"), b"\"AddonInfo\" {}").unwrap();
        std::fs::write(src.join("scripts/vscripts/test.nut"), b"printl(1)").unwrap();
        std::fs::write(src.join("README"), b"x").unwrap();
        let out = tmp.join("out.vpk");
        pack(&src, &out).unwrap();
        let v = Vpk::open(&out).unwrap();
        assert_eq!(v.entries.len(), 3);
        let e = v.find("scripts/vscripts/test.nut").unwrap();
        assert_eq!(v.read(e).unwrap(), b"printl(1)");
        assert!(v.find("readme").is_some());
        assert!(glob_match("scripts/*.nut", "scripts/vscripts/test.nut"));
        std::fs::remove_dir_all(tmp).ok();
    }
}
