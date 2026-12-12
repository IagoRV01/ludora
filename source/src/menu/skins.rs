//! Weapon skins for local CS2 testing (only inside a Ludora test instance).
//!
//! How it works (verified in game): CS2 keeps materials cached, so a skin is applied by compiling
//! a NEW uniquely named material plus a copy of the weapon model whose DefaultMaterialGroup remaps
//! the stock material to it. The compiled files go into the TEST INSTANCE's
//! game/csgo_addons/<addon>/ folder (that is the copy CS2 uses), then `reload_model`.
//! Removing the files from there and reloading brings the stock weapon back.
//!
//! Skin sources:
//!  * Ludora colour presets (tint over the stock texture), for every weapon
//!  * folders with a skin.json in <CS2>/content/csgo_addons/<addon>/ludora_skins/, in Ludora's data
//!    folder (ludora-data/skins/) and in downloaded Workshop items (steamapps/workshop/content/730/<id>/)
//!    skin.json: {"name": "...", "weapon": "ak47" (optional: any), "color": "color.png" (UV texture,
//!    optional), "tint": [r, g, b] (0..1, optional)}

use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Weapon {
    pub key: &'static str,
    pub label: &'static str,
    pub give: &'static str,
    pub model: &'static str, // without .vmdl
}

pub const WEAPONS: &[Weapon] = &[
    Weapon { key: "ak47", label: "AK-47", give: "weapon_ak47", model: "weapons/models/ak47/weapon_rif_ak47" },
    Weapon { key: "m4a4", label: "M4A4", give: "weapon_m4a1", model: "weapons/models/m4a4/weapon_rif_m4a4" },
    Weapon { key: "m4a1_silencer", label: "M4A1-S", give: "weapon_m4a1_silencer", model: "weapons/models/m4a1_silencer/weapon_rif_m4a1_silencer" },
    Weapon { key: "awp", label: "AWP", give: "weapon_awp", model: "weapons/models/awp/weapon_snip_awp" },
    Weapon { key: "deagle", label: "Desert Eagle", give: "weapon_deagle", model: "weapons/models/deagle/weapon_pist_deagle" },
    Weapon { key: "usp_silencer", label: "USP-S", give: "weapon_usp_silencer", model: "weapons/models/usp_silencer/weapon_pist_usp_silencer" },
    Weapon { key: "glock", label: "Glock-18", give: "weapon_glock", model: "weapons/models/glock18/weapon_pist_glock18" },
    Weapon { key: "p250", label: "P250", give: "weapon_p250", model: "weapons/models/p250/weapon_pist_p250" },
    Weapon { key: "famas", label: "FAMAS", give: "weapon_famas", model: "weapons/models/famas/weapon_rif_famas" },
    Weapon { key: "galilar", label: "Galil AR", give: "weapon_galilar", model: "weapons/models/galilar/weapon_rif_galilar" },
    Weapon { key: "aug", label: "AUG", give: "weapon_aug", model: "weapons/models/aug/weapon_rif_aug" },
    Weapon { key: "sg556", label: "SG 553", give: "weapon_sg556", model: "weapons/models/sg556/weapon_rif_sg556" },
    Weapon { key: "ssg08", label: "SSG 08", give: "weapon_ssg08", model: "weapons/models/ssg08/weapon_snip_ssg08" },
    Weapon { key: "mac10", label: "MAC-10", give: "weapon_mac10", model: "weapons/models/mac10/weapon_smg_mac10" },
    Weapon { key: "mp9", label: "MP9", give: "weapon_mp9", model: "weapons/models/mp9/weapon_smg_mp9" },
    Weapon { key: "p90", label: "P90", give: "weapon_p90", model: "weapons/models/p90/weapon_smg_p90" },
];

#[derive(Clone, Debug)]
pub struct Skin {
    pub name: String,
    pub source: String,
    pub weapon: Option<String>,
    pub color: Option<PathBuf>,
    pub tint: Option<[f32; 3]>,
}

pub fn presets() -> Vec<Skin> {
    [("Rojo", [1.0, 0.22, 0.22]), ("Dorado", [1.0, 0.78, 0.28]), ("Azul", [0.3, 0.5, 1.0]), ("Verde", [0.3, 1.0, 0.4]), ("Morado", [0.72, 0.35, 1.0]), ("Negro", [0.16, 0.16, 0.18])]
        .into_iter()
        .map(|(n, t)| Skin { name: n.into(), source: "Ludora".into(), weapon: None, color: None, tint: Some(t) })
        .collect()
}

fn read_skin(dir: &Path, source: &str) -> Option<Skin> {
    let j: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("skin.json")).or_else(|_| std::fs::read(dir.join("ludora_skin.json"))).ok()?).ok()?;
    let color = j["color"].as_str().map(|c| dir.join(c)).filter(|p| p.is_file());
    let tint = j["tint"].as_array().and_then(|a| {
        let v: Vec<f32> = a.iter().filter_map(|x| x.as_f64().map(|f| f as f32)).collect();
        (v.len() == 3).then(|| [v[0], v[1], v[2]])
    });
    if color.is_none() && tint.is_none() {
        return None;
    }
    Some(Skin {
        name: j["name"].as_str().map(|s| s.to_string()).unwrap_or_else(|| dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()),
        source: source.into(),
        weapon: j["weapon"].as_str().map(|s| s.to_lowercase()),
        color,
        tint,
    })
}

/// Presets + every skin.json found locally, in Ludora's data folder and in downloaded Workshop items.
pub fn discover(cs2: &Path, data: &Path) -> Vec<Skin> {
    let mut out = presets();
    let mut dirs: Vec<(PathBuf, String)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(cs2.join("content").join("csgo_addons")) {
        for a in rd.flatten() {
            if let Ok(sk) = std::fs::read_dir(a.path().join("ludora_skins")) {
                for s in sk.flatten() {
                    dirs.push((s.path(), "local".into()));
                }
            }
        }
    }
    if let Ok(rd) = std::fs::read_dir(data.join("skins")) {
        for s in rd.flatten() {
            dirs.push((s.path(), "Ludora".into()));
        }
    }
    // steamapps/workshop/content/730/<id> next to the CS2 install
    if let Some(lib) = cs2.parent().and_then(|c| c.parent()) {
        if let Ok(rd) = std::fs::read_dir(lib.join("workshop").join("content").join("730")) {
            for s in rd.flatten() {
                let id = s.file_name().to_string_lossy().to_string();
                dirs.push((s.path(), format!("Workshop {id}")));
            }
        }
    }
    for (d, src) in dirs {
        if let Some(s) = read_skin(&d, &src) {
            out.push(s);
        }
    }
    out
}

pub fn for_weapon<'a>(skins: &'a [Skin], key: &str) -> Vec<&'a Skin> {
    skins.iter().filter(|s| s.weapon.as_deref().map(|w| w == key).unwrap_or(true)).collect()
}

fn vrf_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let p = exe.parent()?.parent()?.join("tools").join("vrf").join("Source2Viewer-CLI.exe");
    p.is_file().then_some(p)
}

fn no_window(c: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    let _ = c;
}

/// Decompile a stock resource from the game VPK into the addon's content folder (once).
fn decompile(cs2: &Path, content: &Path, resource_c: &str) -> Result<(), String> {
    let vrf = vrf_exe().ok_or("Source2Viewer-CLI not found in ludora/tools/vrf")?;
    let mut c = Command::new(vrf);
    c.arg("-i").arg(cs2.join("game").join("csgo").join("pak01_dir.vpk")).arg("--vpk_filepath").arg(resource_c).arg("-o").arg(content).arg("-d");
    no_window(&mut c);
    let o = c.output().map_err(|e| format!("Source2Viewer: {e}"))?;
    if !o.status.success() {
        return Err(format!("could not decompile {resource_c}"));
    }
    Ok(())
}

/// Stock material the weapon model uses (first weapon-specific .vmat named in its meshes).
fn stock_material(content: &Path, model: &str) -> Option<String> {
    let dir = content.join(Path::new(model).parent()?);
    let mut best: Option<String> = None;
    for e in std::fs::read_dir(&dir).ok()?.flatten() {
        let p = e.path();
        if p.extension().map(|x| x == "dmx").unwrap_or(false) {
            let bytes = std::fs::read(&p).ok()?;
            for chunk in bytes.split(|b| *b == 0) {
                let s = String::from_utf8_lossy(chunk);
                if s.ends_with(".vmat") && s.starts_with("weapons/models/") && !s.contains("/shared/") && !s.contains("sticker") {
                    if !p.to_string_lossy().contains("legacy") || best.is_none() {
                        best = Some(s.to_string());
                    }
                }
            }
        }
    }
    best
}

fn copy_tree(src: &Path, dst: &Path) -> Result<(), String> {
    for e in walkdir::WalkDir::new(src).into_iter().flatten() {
        let rel = e.path().strip_prefix(src).unwrap();
        let out = dst.join(rel);
        if e.file_type().is_dir() {
            std::fs::create_dir_all(&out).map_err(|x| x.to_string())?;
        } else {
            let fresh = match (std::fs::metadata(e.path()).and_then(|m| m.modified()), std::fs::metadata(&out).and_then(|m| m.modified())) {
                (Ok(a), Ok(b)) => a > b,
                _ => true,
            };
            if fresh {
                let _ = std::fs::remove_file(&out); // never write through a hardlink
                std::fs::copy(e.path(), &out).map_err(|x| format!("{}: {x}", out.display()))?;
            }
        }
    }
    Ok(())
}

/// Export the stock colour texture (UV layout) of a weapon so a person or an AI can paint a skin.
pub fn template(cs2: &Path, addon: &str, w: &Weapon, out_dir: &Path) -> Result<PathBuf, String> {
    let content = cs2.join("content").join("csgo_addons").join(addon);
    let stock_vmdl_txt = content.join(format!("{}.stock.vmdl", w.model));
    if !stock_vmdl_txt.is_file() {
        decompile(cs2, &content, &format!("{}.vmdl_c", w.model))?;
        let v = content.join(format!("{}.vmdl", w.model));
        std::fs::rename(&v, &stock_vmdl_txt).map_err(|e| e.to_string())?;
    }
    let mat = stock_material(&content, w.model).ok_or("no material found")?;
    if !content.join(&mat).is_file() {
        decompile(cs2, &content, &format!("{mat}_c"))?;
    }
    let vmat = std::fs::read_to_string(content.join(&mat)).map_err(|e| e.to_string())?;
    let line = vmat.lines().find(|l| l.contains("\"TextureColor1\"") || l.contains("\"TextureColor\"")).ok_or("no colour texture in the material")?;
    let rel = line.split('"').nth(3).ok_or("bad material line")?;
    let src = content.join(rel);
    std::fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    let dst = out_dir.join(format!("{}_color_template.png", w.key));
    std::fs::copy(&src, &dst).map_err(|e| format!("{}: {e}", src.display()))?;
    Ok(dst)
}

/// Compile and install a skin; returns console commands (reload + give).
pub fn apply(cs2: &Path, inst: &Path, addon: &str, w: &Weapon, skin: &Skin, serial: u32) -> Result<Vec<String>, String> {
    let content = cs2.join("content").join("csgo_addons").join(addon);
    let game_addon = cs2.join("game").join("csgo_addons").join(addon);
    let vmdl_src = content.join(format!("{}.vmdl", w.model));
    let stock_vmdl_txt = content.join(format!("{}.stock.vmdl", w.model));
    // 1. stock model (+meshes) and its material as editable sources
    if !stock_vmdl_txt.is_file() {
        decompile(cs2, &content, &format!("{}.vmdl_c", w.model))?;
        std::fs::rename(&vmdl_src, &stock_vmdl_txt).map_err(|e| format!("{}: {e}", vmdl_src.display()))?;
    }
    let mat = stock_material(&content, w.model).ok_or("could not find the weapon's material in its meshes")?;
    let stock_vmat = content.join(&mat);
    if !stock_vmat.is_file() {
        decompile(cs2, &content, &format!("{mat}_c"))?;
    }
    let mut vmat = std::fs::read_to_string(&stock_vmat).map_err(|e| format!("{}: {e}", stock_vmat.display()))?;
    // 2. the skin material (unique name every time: CS2 caches materials by name)
    let new_mat = format!("weapons/ludora/{}_{}.vmat", w.key, serial);
    if let Some(t) = skin.tint {
        let tint = format!("\"g_vColorTint\"\t\"[{:.3} {:.3} {:.3} 0.0]\"", t[0], t[1], t[2]);
        vmat = match vmat.find("\"g_vColorTint\"") {
            Some(i) => {
                let end = vmat[i..].find('\n').map(|n| i + n).unwrap_or(vmat.len());
                format!("{}{}{}", &vmat[..i], tint, &vmat[end..])
            }
            None => vmat.replacen("{", &format!("{{\n\t{tint}"), 1),
        };
    }
    if let Some(color) = &skin.color {
        let rel = format!("weapons/ludora/{}_{}_color.png", w.key, serial);
        std::fs::create_dir_all(content.join("weapons/ludora")).map_err(|e| e.to_string())?;
        std::fs::copy(color, content.join(&rel)).map_err(|e| format!("{}: {e}", color.display()))?;
        let key = if vmat.contains("\"TextureColor1\"") { "\"TextureColor1\"" } else { "\"TextureColor\"" };
        if let Some(i) = vmat.find(key) {
            let end = vmat[i..].find('\n').map(|n| i + n).unwrap_or(vmat.len());
            vmat = format!("{}{}\t\"{}\"{}", &vmat[..i], key, rel, &vmat[end..]);
        }
    }
    std::fs::create_dir_all(content.join("weapons/ludora")).map_err(|e| e.to_string())?;
    std::fs::write(content.join(&new_mat), &vmat).map_err(|e| e.to_string())?;
    // 3. model copy that remaps the stock material to the skin
    let stock = std::fs::read_to_string(&stock_vmdl_txt).map_err(|e| e.to_string())?;
    let remap = format!(
        "\t\t\t{{\n\t\t\t\t_class = \"MaterialGroupList\"\n\t\t\t\tchildren = \n\t\t\t\t[\n\t\t\t\t\t{{\n\t\t\t\t\t\t_class = \"DefaultMaterialGroup\"\n\t\t\t\t\t\tremaps = \n\t\t\t\t\t\t[\n\t\t\t\t\t\t\t{{\n\t\t\t\t\t\t\t\tfrom = \"{mat}\"\n\t\t\t\t\t\t\t\tto = \"{new_mat}\"\n\t\t\t\t\t\t\t}},\n\t\t\t\t\t\t]\n\t\t\t\t\t\tuse_global_default = false\n\t\t\t\t\t\tglobal_default_material = \"\"\n\t\t\t\t\t}},\n\t\t\t\t]\n\t\t\t}},\n"
    );
    let anchor = "\t\t\t{\n\t\t\t\t_class = \"BodyGroupList\"";
    let model_txt = if stock.contains(anchor) { stock.replacen(anchor, &format!("{remap}{anchor}"), 1) } else { stock.replacen("children = \n\t\t[\n", &format!("children = \n\t\t[\n{remap}"), 1) };
    std::fs::write(&vmdl_src, model_txt).map_err(|e| e.to_string())?;
    // 4. compile (material and textures compile as children)
    let rc = cs2.join("game").join("bin").join("win64").join("resourcecompiler.exe");
    let mut c = Command::new(&rc);
    c.arg("-i").arg(&vmdl_src).current_dir(rc.parent().unwrap());
    no_window(&mut c);
    let o = c.output().map_err(|e| format!("resourcecompiler: {e}"))?;
    let out_vmdl = game_addon.join(format!("{}.vmdl_c", w.model));
    if !out_vmdl.is_file() || !game_addon.join(format!("{new_mat}_c")).is_file() {
        return Err(format!("compile failed ({})", String::from_utf8_lossy(&o.stdout).lines().filter(|l| l.contains("ERROR")).next().unwrap_or("see resourcecompiler")));
    }
    // 5. install into the test instance's addon folder (the copy CS2 reads) and reload
    copy_tree(&game_addon.join("weapons"), &inst.join("game").join("csgo_addons").join(addon).join("weapons"))?;
    Ok(vec![format!("reload_model {}.vmdl", w.model), "sv_cheats 1".into(), format!("give {}", w.give)])
}

pub fn remove(inst: &Path, addon: &str, w: &Weapon) -> Vec<String> {
    let f = inst.join("game").join("csgo_addons").join(addon).join(format!("{}.vmdl_c", w.model));
    if f.is_file() && std::fs::remove_file(&f).is_ok() {
        vec![format!("reload_model {}.vmdl", w.model)]
    } else {
        vec![]
    }
}
