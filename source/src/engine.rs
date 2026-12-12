//! Engine detection from a game's install folder, plus modding hints per engine.
//! Heuristics only look at file names (fast, never reads big files).

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

struct Scan {
    files: Vec<PathBuf>, // relative paths, depth-limited
}

impl Scan {
    fn new(root: &Path, depth: usize) -> Scan {
        let mut files = Vec::new();
        for e in WalkDir::new(root).max_depth(depth).into_iter().flatten().take(20000) {
            if let Ok(rel) = e.path().strip_prefix(root) {
                if !rel.as_os_str().is_empty() {
                    files.push(rel.to_path_buf());
                }
            }
        }
        Scan { files }
    }
    fn name_is(&self, name: &str) -> Vec<&PathBuf> {
        self.files
            .iter()
            .filter(|p| p.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case(name)).unwrap_or(false))
            .collect()
    }
    fn ext_is(&self, ext: &str) -> Vec<&PathBuf> {
        self.files
            .iter()
            .filter(|p| p.extension().map(|e| e.to_string_lossy().eq_ignore_ascii_case(ext)).unwrap_or(false))
            .collect()
    }
    fn name_ends(&self, suffix: &str) -> Vec<&PathBuf> {
        let suffix = suffix.to_lowercase();
        self.files
            .iter()
            .filter(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase().ends_with(&suffix)).unwrap_or(false))
            .collect()
    }
}

fn s(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

pub fn detect(install: &Path) -> Value {
    if !install.is_dir() {
        return json!({"engine": "unknown", "reason": "install folder missing"});
    }
    let sc = Scan::new(install, 4);
    let mut evidence: Vec<String> = Vec::new();

    // ---- Source 2 (gameinfo.gi)
    let gi = sc.name_is("gameinfo.gi");
    if !gi.is_empty() {
        let mods: Vec<String> = gi.iter().filter_map(|p| p.parent().map(s)).collect();
        evidence.push(format!("gameinfo.gi in {}", mods.join(", ")));
        return json!({
            "engine": "source2",
            "evidence": evidence,
            "mod_dirs": mods,
            "content_archives": sc.name_ends("_dir.vpk").iter().map(|p| s(p)).take(40).collect::<Vec<_>>(),
            "modding": {
                "summary": "Source 2. Content is in VPK v2 archives; addons are built with the official Workshop Tools (launch with -tools). Use vpk_list / vpk_extract to browse assets.",
                "launch_options": ["-console", "-dev", "-tools", "-insecure (offline testing, keeps you off VAC servers)"],
                "tools": ["Steam Workshop Tools (DLC/tool of the game)", "Source 2 Viewer (ValveResourceFormat)", "steamai vpk_list / vpk_extract"],
                "notes": ["Never inject or modify files of VAC-protected games for online play; use -insecure and local servers."],
            }
        });
    }

    // ---- Source 1 (gameinfo.txt)
    let gt = sc.name_is("gameinfo.txt");
    if !gt.is_empty() {
        let mods: Vec<String> = gt.iter().filter_map(|p| p.parent().map(s)).collect();
        evidence.push(format!("gameinfo.txt in {}", mods.join(", ")));
        let main_mod = mods.iter().find(|m| !m.is_empty() && !m.eq_ignore_ascii_case("hl2") && !m.contains('/')).cloned()
            .or_else(|| mods.first().cloned()).unwrap_or_default();
        let has_addons = sc.files.iter().any(|p| s(p).eq_ignore_ascii_case(&format!("{main_mod}/addons")));
        let mut mod_paths = vec![
            json!({"path": format!("{main_mod}/custom"), "what": "loose files or .vpk overriding game content (TF2, CS:S, HL2:DM, Garry's Mod uses addons/)"}),
            json!({"path": format!("{main_mod}/cfg/autoexec.cfg"), "what": "console commands run at startup"}),
            json!({"path": format!("{main_mod}/maps"), "what": "compiled .bsp maps"}),
        ];
        if has_addons {
            mod_paths.insert(0, json!({"path": format!("{main_mod}/addons"), "what": "addon .vpk files with addoninfo.txt (Left 4 Dead 1/2, Garry's Mod, Portal 2 DLC style)"}));
        }
        return json!({
            "engine": "source",
            "evidence": evidence,
            "mod_dirs": mods,
            "main_mod_dir": main_mod,
            "content_archives": sc.name_ends("_dir.vpk").iter().map(|p| s(p)).take(40).collect::<Vec<_>>(),
            "modding": {
                "summary": "Source engine (GoldSrc successor). Assets are in VPK archives (vpk_list/vpk_extract), overrides go in custom/ or addons/. Scripts: VScript (Squirrel) in scripts/vscripts, configs in cfg/. Pack an addon with vpk_pack.",
                "mod_paths": mod_paths,
                "launch_options": ["-console", "-dev", "-condebug (writes console.log in the mod folder)", "-novid", "-insecure (offline testing)", "+map <name>"],
                "tools": ["Authoring Tools / SDK (Hammer, Faceposer) from the Steam Tools library", "Crowbar (model decompile/compile)", "VTFEdit (textures)", "steamai vpk_list / vpk_extract / vpk_pack"],
                "log_file": format!("{main_mod}/console.log (needs -condebug)"),
            }
        });
    }

    // ---- GoldSrc
    if !sc.name_is("hl.exe").is_empty() || !sc.name_is("liblist.gam").is_empty() {
        return json!({"engine": "goldsrc", "evidence": ["hl.exe / liblist.gam"],
            "modding": {"summary": "GoldSrc (Half-Life 1). Mods are folders next to valve/ with liblist.gam; assets in .wad/.mdl/.bsp loose files.",
            "launch_options": ["-console", "-dev", "-game <modfolder>"]}});
    }

    // ---- Unity
    let data_dirs: Vec<&PathBuf> = sc.files.iter().filter(|p| p.components().count() == 1 && s(p).to_lowercase().ends_with("_data")).collect();
    let unity_player = !sc.name_is("UnityPlayer.dll").is_empty() || data_dirs.iter().any(|d| install.join(d).join("globalgamemanagers").exists() || install.join(d).join("mainData").exists());
    if unity_player {
        let il2cpp = !sc.name_is("GameAssembly.dll").is_empty();
        let managed: Vec<String> = data_dirs.iter().map(|d| format!("{}/Managed", s(d))).filter(|m| install.join(m).is_dir()).collect();
        let loader = if install.join("BepInEx").is_dir() { Some("BepInEx") } else if install.join("MelonLoader").is_dir() { Some("MelonLoader") } else { None };
        return json!({
            "engine": "unity",
            "scripting_backend": if il2cpp { "il2cpp" } else { "mono" },
            "data_dirs": data_dirs.iter().map(|p| s(p)).collect::<Vec<_>>(),
            "managed_dirs": managed,
            "mod_loader_installed": loader,
            "modding": {
                "summary": if il2cpp { "Unity IL2CPP: game code is native (GameAssembly.dll). Dump metadata with Il2CppDumper/Cpp2IL, then mod via BepInEx 6 (IL2CPP) or MelonLoader." }
                           else { "Unity Mono: game code is in <Game>_Data/Managed/Assembly-CSharp.dll. Decompile with ILSpy/dnSpyEx, patch at runtime with BepInEx 5 + Harmony plugins in BepInEx/plugins." },
                "mod_paths": [{"path": "BepInEx/plugins", "what": "BepInEx plugin DLLs"}, {"path": "Mods", "what": "MelonLoader mods"}],
                "tools": ["BepInEx", "MelonLoader", "ILSpy / dnSpyEx", "AssetRipper / UABEA (assets)", "Il2CppDumper (IL2CPP)"],
                "log_file": "BepInEx/LogOutput.log or %USERPROFILE%/AppData/LocalLow/<Company>/<Game>/Player.log",
            }
        });
    }

    // ---- Unreal
    let paks = sc.ext_is("pak");
    let ue_engine = sc.files.iter().any(|p| p.components().count() == 1 && s(p).eq_ignore_ascii_case("Engine"));
    if ue_engine || paks.iter().any(|p| s(p).contains("/Content/Paks/")) {
        let paks_dir = paks.iter().find(|p| s(p).contains("/Content/Paks/")).and_then(|p| p.parent()).map(s);
        return json!({
            "engine": "unreal",
            "paks_dir": paks_dir,
            "pak_files": paks.iter().map(|p| s(p)).take(40).collect::<Vec<_>>(),
            "utoc_iostore": !sc.ext_is("utoc").is_empty(),
            "modding": {
                "summary": "Unreal Engine. Content is in .pak (and .utoc/.ucas IoStore on UE5). Mods are usually extra paks named *_P.pak in Content/Paks/~mods; scripting via UE4SS (Lua).",
                "mod_paths": [{"path": paks_dir.map(|d| format!("{d}/~mods")), "what": "patch paks (*_P.pak) load after the base game"}],
                "tools": ["FModel (browse/export assets)", "UE4SS (Lua scripting, live property dumper)", "repak / UnrealPak (pack mods)", "UAssetGUI"],
            }
        });
    }

    // ---- Unreal Engine 1/2 (System/*.u packages)
    if sc.files.iter().any(|p| s(p).to_lowercase().starts_with("system/") && s(p).to_lowercase().ends_with(".u")) {
        return json!({"engine": "unreal_legacy", "modding": {"summary": "Unreal Engine 1/2. Code packages are System/*.u (UnrealScript), settings in System/*.ini. Mods use the bundled editor (UnrealEd) or UTPT/UE Explorer to inspect packages.", "mod_paths": [{"path": "System", "what": ".u packages and .ini"}, {"path": "Maps", "what": "maps"}], "tools": ["UE Explorer", "UnrealEd (if shipped)", "UModel (asset export)"]}});
    }
    // ---- LÖVE (Lua)
    if !sc.name_is("love.dll").is_empty() {
        return json!({"engine": "love2d", "modding": {"summary": "LÖVE (Lua). The game's Lua sources are a zip appended to the executable: open the .exe with 7-Zip to read them. Runtime mods via the 'lovely' injector (e.g. Balatro + Steamodded) with mods in %APPDATA%/<Game>/Mods.", "tools": ["7-Zip (read the fused zip)", "lovely-injector", "Steamodded (Balatro)"]}});
    }
    // ---- BeamNG
    if sc.files.iter().any(|p| s(p).to_lowercase().starts_with("beamng.drive")) || install.join("BeamNG.drive.exe").exists() {
        return json!({"engine": "beamng", "modding": {"summary": "BeamNG (Torque3D-derived, Lua + JBeam). Mods are .zip files in the user folder (%LOCALAPPDATA%/BeamNG/BeamNG.drive/current/mods); unpacked mods in mods/unpacked. Vehicles are JBeam (JSON-like), game logic is Lua.", "log_file": "%LOCALAPPDATA%/BeamNG/BeamNG.drive/current/beamng.log", "tools": ["in-game World Editor (F11)", "Lua console (~)"]}});
    }
    // ---- SCS Prism3D (ETS2 / ATS)
    if !sc.ext_is("scs").is_empty() {
        return json!({"engine": "prism3d", "modding": {"summary": "SCS Prism3D. Game data in .scs archives (zip/HashFS). Mods are .scs/.zip in Documents/<Game>/mod and get enabled in the in-game Mod Manager.", "mod_paths": [{"path": "%USERPROFILE%/Documents/<Game>/mod", "what": "mod archives"}], "launch_options": ["-console (with uset g_console 1 in config.cfg)"], "tools": ["SCS Extractor", "SCS Blender Tools"]}});
    }
    // ---- Godot
    let mut pcks = sc.ext_is("pck");
    let godot_embedded: Vec<&PathBuf> = sc.files.iter().filter(|p| { let n = s(p).to_lowercase(); n.contains("godot") || n.contains(".template_release.") || n.contains(".template_debug.") }).collect();
    if pcks.is_empty() && !godot_embedded.is_empty() {
        pcks = godot_embedded;
    }
    if !pcks.is_empty() {
        return json!({"engine": "godot", "pck_files": pcks.iter().map(|p| s(p)).collect::<Vec<_>>(),
            "modding": {"summary": "Godot. Game data in .pck; GDScript can be recovered with gdsdecomp (GDRE Tools). Many games support loading extra .pck files.", "tools": ["GDRE Tools (gdsdecomp)", "Godot editor of matching version"]}});
    }
    // ---- GameMaker
    if !sc.name_is("data.win").is_empty() {
        return json!({"engine": "gamemaker", "modding": {"summary": "GameMaker. All code and assets are in data.win; edit with UndertaleModTool (GML decompiler, sprite editor).", "tools": ["UndertaleModTool"]}});
    }
    // ---- Ren'Py
    if sc.files.iter().any(|p| s(p).eq_ignore_ascii_case("renpy")) {
        return json!({"engine": "renpy", "modding": {"summary": "Ren'Py (Python). Scripts are .rpy/.rpyc in game/, archives .rpa. Unpack with rpatool, decompile with unrpyc; drop new .rpy files into game/.", "mod_paths": [{"path": "game", "what": "scripts and assets"}], "tools": ["unrpyc", "rpatool"]}});
    }
    // ---- RPG Maker
    if !sc.name_is("rpg_core.js").is_empty() || !sc.name_is("rmmz_core.js").is_empty() || !sc.ext_is("rgss3a").is_empty() {
        return json!({"engine": "rpgmaker", "modding": {"summary": "RPG Maker. MV/MZ: data is plain JSON in www/data or data/, plugins in js/plugins (JavaScript). XP/VX use encrypted .rgss archives.", "mod_paths": [{"path": "www/js/plugins.js", "what": "plugin list"}, {"path": "www/data", "what": "maps, actors, items as JSON"}]}});
    }
    // ---- Bethesda Creation / Gamebryo
    if !sc.ext_is("esm").is_empty() {
        return json!({"engine": "creation", "modding": {"summary": "Bethesda Creation/Gamebryo. Plugins (.esp/.esl/.esm) and .ba2/.bsa archives in Data/. Script extenders (SKSE/F4SE/SFSE) for native mods.", "mod_paths": [{"path": "Data", "what": "plugins + loose files"}], "tools": ["xEdit", "Creation Kit (Steam tool)", "Mod Organizer 2", "BAE (archives)"]}});
    }
    // ---- RAGE
    if sc.files.iter().any(|p| s(p).to_lowercase().ends_with(".rpf")) {
        return json!({"engine": "rage", "modding": {"summary": "Rockstar RAGE. Data in .rpf archives; native mods via ASI loaders (ScriptHookV for GTA V). Story mode only: never use mods online.", "mod_paths": [{"path": "mods", "what": "OpenIV mods folder (copy of rpfs)"}, {"path": "scripts", "what": ".NET / Lua scripts with ScriptHookVDotNet"}], "tools": ["OpenIV / CodeWalker", "ScriptHookV + ASI Loader"]}});
    }
    // ---- XNA / FNA / MonoGame
    if !sc.name_is("FNA.dll").is_empty() || !sc.name_is("MonoGame.Framework.dll").is_empty() || !sc.name_is("Microsoft.Xna.Framework.dll").is_empty() || !sc.ext_is("xnb").is_empty() {
        let terraria = !sc.name_is("Terraria.exe").is_empty();
        return json!({"engine": "xna_family", "modding": {
            "summary": if terraria { "Terraria (XNA/.NET). Use tModLoader (free on Steam, app 1281930) for mods; mods are C# compiled by tModLoader, sources in Documents/My Games/Terraria/tModLoader/ModSources." }
                       else { "XNA/FNA/MonoGame (.NET). Game code is a managed exe/dll: decompile with ILSpy, patch with Harmony or MonoMod. Content in Content/*.xnb." },
            "tools": ["ILSpy", "MonoMod / Harmony", "xnbcli (Content/*.xnb)"]}});
    }
    // ---- Electron / web
    if sc.files.iter().any(|p| s(p).to_lowercase().ends_with("resources/app.asar")) {
        return json!({"engine": "electron", "modding": {"summary": "Electron/HTML5. Game is JavaScript in resources/app.asar (extract with `npx asar extract`)."}});
    }
    // ---- Java
    if !sc.ext_is("jar").is_empty() {
        return json!({"engine": "java", "modding": {"summary": "Java game: classes in .jar files (decompile with Vineflower/CFR)."}});
    }
    let exes: Vec<String> = sc.ext_is("exe").iter().map(|p| s(p)).take(10).collect();
    json!({"engine": "unknown", "executables": exes})
}
