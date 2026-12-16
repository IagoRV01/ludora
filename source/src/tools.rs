//! The tool catalogue: one definition (name, description, JSON schema) and one
//! handler per tool. MCP, HTTP and the CLI all go through `call`.

use crate::actions::{self, LaunchReq};
use crate::steam::{self, Res};
use crate::{config, files, store, vpk};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: Value,
    pub writes: bool,
}

fn app_prop() -> Value {
    json!({"type": ["integer", "string"], "description": "Steam app id (e.g. 550) or game name, full or partial (e.g. \"left 4 dead 2\")"})
}
fn instance_prop() -> Value {
    json!({"type": "string", "default": "test", "description": "test instance name (with root=instance)"})
}
fn root_prop() -> Value {
    json!({"type": "string", "enum": ["install", "instance", "workshop", "userdata", "sourcemods", "steam", "data"], "default": "install",
           "description": "Which folder `path` is relative to: install = the game's install folder, workshop = downloaded Workshop items, userdata = this game's per-account data (cloud saves in remote/), sourcemods = steamapps/sourcemods, instance = a test instance of the game (see test_instance_create; name in `instance`, default test; the real install is never modified), steam = the whole Steam folder READ-ONLY (manifests, appcache, workshop, shader cache, logs; account/profile/login files are always hidden), data = ludora's own scratch folder (extractions, packs)"})
}

pub fn catalogue() -> Vec<Tool> {
    let mut t = vec![
        Tool { name: "status", writes: false,
            description: "Start here. Whether the Steam client runs and someone is signed in, the game currently running, library folders with free space.",
            schema: json!({"type": "object", "properties": {}}) },
        Tool { name: "list_installed", writes: false,
            description: "Games installed on this PC with app id, install folder, size, build, last played and whether they are ready to play or need an update.",
            schema: json!({"type": "object", "properties": {
                "filter": {"type": "string", "description": "substring of the name"},
                "include_tools": {"type": "boolean", "default": false, "description": "also list redistributables, SDKs, dedicated servers, Proton"}}}) },
        Tool { name: "list_library", writes: false,
            description: "Every game in the signed-in account's library (installed or not) with playtime and last played.",
            schema: json!({"type": "object", "properties": {
                "filter": {"type": "string"},
                "sort": {"type": "string", "enum": ["name", "playtime", "recent"], "default": "name"},
                "limit": {"type": "integer", "default": 200}}}) },
        Tool { name: "game_info", writes: false,
            description: "Everything about one game: install folder, size, build, launch configurations (executables + arguments), user launch options, playtime, achievements, running processes, detected engine with modding guide (where mods go, useful launch options, tools), Workshop summary, cloud-save folder.",
            schema: json!({"type": "object", "required": ["app"], "properties": {"app": app_prop()}}) },
        Tool { name: "mod_guide", writes: false,
            description: "CALL THIS FIRST when asked to create or install a mod. Everything needed to mod one game: engine (local file detection cross-checked with PCGamingWiki and Wikidata), how mods work for that engine (steps, scripting language, file formats, tools with links), game-specific notes, concrete mod folders on this PC, PCGamingWiki's modding sections, launch options, config/save paths, graphics API, anti-cheat, community hubs (Workshop, Thunderstore, Nexus, ModDB) and next steps. Works for games that aren't installed or owned too. Online data is cached for 14 days.",
            schema: json!({"type": "object", "required": ["app"], "properties": {"app": app_prop(),
                "refresh": {"type": "boolean", "default": false, "description": "ignore the cache and fetch online data again"}}}) },
        Tool { name: "engine_guide", writes: false,
            description: "Modding guide for an engine by name (RAGE, Source, Source 2, Unity, Unreal Engine 4, Creation Engine, REDengine, RE Engine, Frostbite, Godot, GameMaker, Ren'Py, ...). Without engine: lists the known engines.",
            schema: json!({"type": "object", "properties": {"engine": {"type": "string"}}}) },
        Tool { name: "test_instance_create", writes: true,
            description: "Make a TEST INSTANCE of any installed game: a disposable mirror of its install folder built from hardlinks (no extra disk space, seconds to create) where mods can be installed and tested without ever touching the real install. Config/text files are real copies so the game can't rewrite the originals. Then install mods with files_write root=instance and start it with test_instance_launch.",
            schema: json!({"type": "object", "required": ["app"], "properties": {"app": app_prop(),
                "name": {"type": "string", "default": "test"},
                "allow_copy": {"type": "boolean", "default": false, "description": "copy files when hardlinks are impossible (different drive); can use a lot of disk"},
                "kind": {"type": "string", "enum": ["mirror", "overlay"], "default": "mirror", "description": "mirror = hardlink copy launched directly from its own folder. overlay = only the mod files; for games that must start from their real folder through Steam (Proton on Linux, external launchers like Rockstar's): the launch moves them into the install and the watcher takes them out when the game closes, so Steam's Play button stays vanilla"},
                "swap_prefix": {"type": "array", "items": {"type": "string"}, "description": "overlay + Proton only: folders inside the game's prefix (relative to pfx/, e.g. drive_c/users/steamuser/Documents/Rockstar Games/GTA V) swapped with the instance's own copy while it runs: separate saves/settings"}}}) },
        Tool { name: "test_instance_launch", writes: false,
            description: "Start a game from one of its test instances. Mirror instances: direct launch of the game's executable, SteamAppId set, stdout/stderr captured to a log. Overlay instances: the mod files go into the real install, the game starts through Steam, and a watcher takes them out again when it closes. Add the game's own test flags in args (e.g. CS2: -tools -insecure -addon <name>).",
            schema: json!({"type": "object", "required": ["app"], "properties": {"app": app_prop(), "name": {"type": "string", "default": "test"},
                "args": {"type": ["array", "string"], "items": {"type": "string"}}, "config_index": {"type": "string"},
                "wait_seconds": {"type": "integer", "default": 0}, "dry_run": {"type": "boolean", "default": false}}}) },
        Tool { name: "test_instance_restore", writes: true,
            description: "Overlay instances: take the mod files back out of the real install (and swap the prefix folders back) now. The watcher does this by itself when the game closes; use it after a crash or reboot. Refuses while the game runs.",
            schema: json!({"type": "object", "required": ["app"], "properties": {"app": app_prop(), "name": {"type": "string", "description": "only this instance (default: every applied one)"}}}) },
        Tool { name: "test_instance_list", writes: false,
            description: "Test instances Ludora has made (game, name, folder, running).",
            schema: json!({"type": "object", "properties": {"app": app_prop()}}) },
        Tool { name: "test_instance_stop", writes: false,
            description: "Close every process running from a test instance.",
            schema: json!({"type": "object", "required": ["app"], "properties": {"app": app_prop(), "name": {"type": "string", "default": "test"}}}) },
        Tool { name: "test_instance_delete", writes: true,
            description: "Delete a test instance (removes only its links and copies; the real install is not affected).",
            schema: json!({"type": "object", "required": ["app"], "properties": {"app": app_prop(), "name": {"type": "string", "default": "test"}}}) },
        Tool { name: "game_status", writes: false,
            description: "Quick state of one game: installed, update/download progress, running processes (pid, memory).",
            schema: json!({"type": "object", "required": ["app"], "properties": {"app": app_prop()}}) },
        Tool { name: "launch_game", writes: false,
            description: "Start a game. mode=steam (default) launches through the Steam client exactly like the Play button. mode=direct runs the game's executable itself with SteamAppId set and captures stdout/stderr to a log file (good for mod testing, no Steam dialogs). Use dry_run to see the command first.",
            schema: json!({"type": "object", "required": ["app"], "properties": {
                "app": app_prop(),
                "args": {"type": ["array", "string"], "items": {"type": "string"}, "description": "extra command-line arguments, e.g. [\"-console\", \"-novid\", \"+map\", \"c1m1_hotel\"]"},
                "mode": {"type": "string", "enum": ["steam", "direct"], "default": "steam"},
                "config_index": {"type": "string", "description": "launch configuration index from game_info (direct mode)"},
                "wait_seconds": {"type": "integer", "default": 0, "description": "wait up to N seconds (max 120) for the game process to appear and return its pid"},
                "dry_run": {"type": "boolean", "default": false}}}) },
        Tool { name: "stop_game", writes: false,
            description: "Terminate every process running from the game's install folder.",
            schema: json!({"type": "object", "required": ["app"], "properties": {"app": app_prop()}}) },
        Tool { name: "client_action", writes: false,
            description: "Game actions in the Steam client: install, validate (restores original files, undoing manual mods), store_page, library_page, workshop_page, properties, backup, downloads, library, start (silent, tray only), start_visible, shutdown. Install shows a Steam confirmation dialog. Uninstalling games and social, profile, support and account features are intentionally not available.",
            schema: json!({"type": "object", "required": ["action"], "properties": {
                "action": {"type": "string", "enum": ["install", "validate", "store_page", "library_page", "workshop_page", "properties", "backup", "downloads", "library", "start", "start_visible", "shutdown"]},
                "app": app_prop(),
                "dry_run": {"type": "boolean", "default": false}}}) },
        Tool { name: "workshop_items", writes: false,
            description: "Steam Workshop items downloaded for a game: id, folder on disk, files, size, update time, optional titles.",
            schema: json!({"type": "object", "required": ["app"], "properties": {"app": app_prop(),
                "with_titles": {"type": "boolean", "default": true, "description": "fetch titles from the public Steam API"},
                "filter": {"type": "string", "description": "substring of title or id"},
                "limit": {"type": "integer", "default": 100}}}) },
        Tool { name: "workshop_upload", writes: true,
            description: "Save a mod to the Steam Workshop so it is never lost (e.g. if the PC is turned off): uploads a folder as a PRIVATE item (always private) through the official Steamworks API with the signed-in Steam client. A human reviews it on the item page and changes the visibility there. Pass item_id to update an existing item. Use dry_run to check that the account can upload for this game without creating anything. While it runs, Steam shows the user as playing that game for a moment.",
            schema: json!({"type": "object", "required": ["app", "content_dir"], "properties": {"app": app_prop(),
                "content_dir": {"type": "string", "description": "folder to upload: absolute, or relative to Ludora's data folder"},
                "title": {"type": "string", "description": "required for a new item"},
                "description": {"type": "string"},
                "preview": {"type": "string", "description": "preview image (png/jpg, < 1 MB): absolute or data-relative"},
                "tags": {"type": ["array", "string"], "items": {"type": "string"}},
                "change_note": {"type": "string", "default": "Uploaded by Ludora"},
                "visibility": {"type": "string", "enum": ["private"], "default": "private", "description": "always private"},
                "item_id": {"type": "string", "description": "existing Workshop item id to update"},
                "dry_run": {"type": "boolean", "default": false}}}) },
        Tool { name: "workshop_download", writes: false,
            description: "Download a Steam Workshop item (yours, including private ones, or anyone's public item) through the signed-in Steam client, into steamapps/workshop/content/<app>/<id>/. Use it to try other people's or your own uploaded mods and skins (the CS2 mod menu picks up folders with a skin.json).",
            schema: json!({"type": "object", "required": ["app", "item_id"], "properties": {"app": app_prop(), "item_id": {"type": ["string", "integer"]}}}) },
        Tool { name: "workshop_my_uploads", writes: false,
            description: "Workshop items uploaded through Ludora (id, title, visibility, url) so an agent can find and update its earlier work.",
            schema: json!({"type": "object", "properties": {"app": app_prop()}}) },
        Tool { name: "weapon_skin_template", writes: false,
            description: "Counter-Strike 2: export the stock colour texture (UV layout PNG) of a weapon so you can paint a skin. Save your PNG with a skin.json ({\"name\", \"weapon\", \"color\": \"color.png\"} or {\"tint\": [r,g,b]}) in ludora-data/skins/<name>/ (files_write root=data) and the person can try it from the Ludora mod menu (Skins de armas); upload the folder with workshop_upload (private) to share it. Weapon keys: ak47, m4a4, m4a1_silencer, awp, deagle, usp_silencer, glock, p250, famas, galilar, aug, sg556, ssg08, mac10, mp9, p90.",
            schema: json!({"type": "object", "required": ["weapon"], "properties": {"weapon": {"type": "string"}}}) },
        Tool { name: "game_console", writes: false,
            description: "Send console commands to a running Source 2 game started in tools mode (CS2: -tools) and return what the console printed: test a mod live (setmodel, thirdperson, map, exec...), read errors, check cvars. Local socket 127.0.0.1:29000 (VConsole).",
            schema: json!({"type": "object", "required": ["commands"], "properties": {
                "commands": {"type": ["array", "string"], "items": {"type": "string"}, "description": "one command or a list, e.g. [\"sv_cheats 1\", \"thirdperson\"]"},
                "wait_ms": {"type": "integer", "default": 1500, "description": "how long to collect output"},
                "port": {"type": "integer", "default": 29000}}}) },
        Tool { name: "game_logs", writes: false,
            description: "Find a game's log files (Source console.log, Unity Player.log, BepInEx/MelonLoader logs, crash dumps, ludora direct-launch logs) and return the tail of the newest one.",
            schema: json!({"type": "object", "required": ["app"], "properties": {"app": app_prop(), "tail_lines": {"type": "integer", "default": 80}}}) },
        Tool { name: "files_list", writes: false,
            description: "List files inside a game's folders (sandboxed: paths cannot leave the chosen root).",
            schema: json!({"type": "object", "properties": {"app": app_prop(), "root": root_prop(), "instance": instance_prop(),
                "path": {"type": "string", "default": "", "description": "folder relative to root"},
                "depth": {"type": "integer", "default": 1, "description": "recursion depth (1 = this folder only)"},
                "pattern": {"type": "string", "description": "glob (*.cfg, maps/*.bsp) or substring filter"},
                "limit": {"type": "integer", "default": 300}}}) },
        Tool { name: "files_read", writes: false,
            description: "Read a file in a game's folders. Text comes back with line numbers (use start_line/max_lines or tail_lines); binary as a hex preview or base64.",
            schema: json!({"type": "object", "required": ["path"], "properties": {"app": app_prop(), "root": root_prop(), "instance": instance_prop(),
                "path": {"type": "string"},
                "encoding": {"type": "string", "enum": ["auto", "text", "hex", "base64"], "default": "auto"},
                "start_line": {"type": "integer", "default": 1},
                "max_lines": {"type": "integer", "default": 400},
                "tail_lines": {"type": "integer"},
                "max_bytes": {"type": "integer", "default": 200000}}}) },
        Tool { name: "files_search", writes: false,
            description: "Regex search through the text files of a game's folders (configs, scripts, gameinfo, localisation). Binary and >16 MB files are skipped.",
            schema: json!({"type": "object", "required": ["regex"], "properties": {"app": app_prop(), "root": root_prop(), "instance": instance_prop(),
                "path": {"type": "string", "default": ""},
                "regex": {"type": "string"},
                "file_glob": {"type": "string", "description": "only files matching, e.g. *.txt or *.nut"},
                "ignore_case": {"type": "boolean", "default": true},
                "max_results": {"type": "integer", "default": 100}}}) },
        Tool { name: "files_write", writes: true,
            description: "Create or overwrite a file in a game's folders (installing a mod, editing a config). The original is backed up automatically the first time a file is touched, so mod_restore can undo everything. Give content (text), content_base64 (binary) or source_path (copy a file from anywhere on disk, e.g. a built mod).",
            schema: json!({"type": "object", "required": ["path"], "properties": {"app": app_prop(), "root": root_prop(), "instance": instance_prop(),
                "path": {"type": "string"},
                "content": {"type": "string"},
                "content_base64": {"type": "string"},
                "source_path": {"type": "string"},
                "append": {"type": "boolean", "default": false}}}) },
        Tool { name: "files_delete", writes: true,
            description: "Delete one file from a game's folders (backed up first, restorable with mod_restore).",
            schema: json!({"type": "object", "required": ["path"], "properties": {"app": app_prop(), "root": root_prop(), "instance": instance_prop(), "path": {"type": "string"}}}) },
        Tool { name: "mod_backups", writes: false,
            description: "List every file ludora has changed, created or deleted for a game, with the backup of the original.",
            schema: json!({"type": "object", "properties": {"app": app_prop()}}) },
        Tool { name: "mod_restore", writes: true,
            description: "Undo changes: restore originals and remove files that mods added. Without path, reverts the game to its pre-ludora state.",
            schema: json!({"type": "object", "required": ["app"], "properties": {"app": app_prop(),
                "path": {"type": "string", "description": "only this file or folder (relative path as shown by mod_backups)"}}}) },
        Tool { name: "vpk_list", writes: false,
            description: "Game archives: Valve VPK (Source / Source 2) and Garry's Mod .gma (Workshop addons). Without vpk: lists the VPKs in the game. With vpk: lists files inside it, filterable by glob. Workshop .gma files: use the absolute path from workshop_items.",
            schema: json!({"type": "object", "properties": {"app": app_prop(),
                "vpk": {"type": "string", "description": "*_dir.vpk path relative to the install folder, or absolute"},
                "filter": {"type": "string", "description": "glob like scripts/vscripts/*.nut or substring"},
                "offset": {"type": "integer", "default": 0},
                "limit": {"type": "integer", "default": 300}}}) },
        Tool { name: "vpk_extract", writes: false,
            description: "Extract files from a VPK or .gma into ludora's data folder (or return one small text file inline). The game itself is never modified.",
            schema: json!({"type": "object", "required": ["vpk"], "properties": {"app": app_prop(),
                "vpk": {"type": "string"},
                "files": {"type": "array", "items": {"type": "string"}, "description": "exact paths inside the VPK"},
                "filter": {"type": "string", "description": "glob/substring: extract every match"},
                "inline": {"type": "boolean", "default": false, "description": "return the content of a single text file instead of writing it"},
                "max_files": {"type": "integer", "default": 5000}}}) },
        Tool { name: "vpk_pack", writes: true,
            description: "Pack a folder into a single-file VPK v1 (Left 4 Dead 1/2, Portal 2, Garry's Mod, Alien Swarm addon format). With app and a relative output, the VPK is installed into the game folder with backup tracking (e.g. output=left4dead2/addons/mymod.vpk).",
            schema: json!({"type": "object", "required": ["source_dir", "output"], "properties": {"app": app_prop(),
                "source_dir": {"type": "string", "description": "absolute folder, or relative to ludora's data folder"},
                "output": {"type": "string", "description": "absolute .vpk path, or relative to the game's install folder when app is given"},
                "instance": {"type": "string", "description": "install into this test instance instead of the real game"}}}) },
        Tool { name: "store_search", writes: false,
            description: "Find games in the store by name and/or tags (genres like \"Zombies\", \"Co-op\", \"Moddable\", \"Level Editor\"), sorted and price-filtered. Games only.",
            schema: json!({"type": "object", "properties": {
                "term": {"type": "string", "description": "name or keywords"},
                "tags": {"type": ["array", "string"], "items": {"type": "string"}, "description": "store tag names, all must match, e.g. [\"Zombies\", \"Co-op\"]"},
                "sort": {"type": "string", "enum": ["relevance", "reviews", "release", "price", "top_sellers"], "default": "relevance"},
                "max_price": {"type": "integer", "description": "maximum price in whole currency units (0 = free only)"},
                "count": {"type": "integer", "default": 25}}}) },
        Tool { name: "store_browse", writes: false,
            description: "Current store front lists: top_sellers, new_releases, specials (discounts), coming_soon.",
            schema: json!({"type": "object", "properties": {"list": {"type": "string", "enum": ["top_sellers", "new_releases", "specials", "coming_soon"], "default": "top_sellers"}}}) },
        Tool { name: "recommend_games", writes: false,
            description: "Personal recommendations of games the user does not own yet. Built from the tags of their most played games (weighted by playtime), or similar to one game (based_on), or from given tags. Each result says which tags matched.",
            schema: json!({"type": "object", "properties": {
                "based_on": app_prop(),
                "tags": {"type": ["array", "string"], "items": {"type": "string"}, "description": "use these tags instead of the library profile"},
                "count": {"type": "integer", "default": 15},
                "max_price": {"type": "integer", "description": "maximum price in whole currency units"},
                "include_owned": {"type": "boolean", "default": false}}}) },
        Tool { name: "list_tags", writes: false,
            description: "All store tag names (genres, themes, features) usable in store_search / recommend_games.",
            schema: json!({"type": "object", "properties": {"filter": {"type": "string"}}}) },
        Tool { name: "store_details", writes: false,
            description: "Public store page data for an app: description, genres, price, platforms, requirements, Workshop support.",
            schema: json!({"type": "object", "required": ["app"], "properties": {"app": app_prop()}}) },
        Tool { name: "set_launch_options", writes: true,
            description: "Set the persistent launch options shown in the game's Steam properties. Only possible while Steam is closed (Steam rewrites its config on exit); the previous config is backed up.",
            schema: json!({"type": "object", "required": ["app", "options"], "properties": {"app": app_prop(), "options": {"type": "string", "description": "e.g. -novid -console %command%"}}}) },
        Tool { name: "config_get", writes: false,
            description: "Show ludora settings and what each one does.",
            schema: json!({"type": "object", "properties": {}}) },
        Tool { name: "config_set", writes: false,
            description: "Change a ludora setting (webapi_key, country, language, allow_writes). Empty value removes it.",
            schema: json!({"type": "object", "required": ["key", "value"], "properties": {"key": {"type": "string"}, "value": {"type": "string"}}}) },
    ];
    t.shrink_to_fit();
    t
}

// ---------------------------------------------------------------- arg helpers

fn s<'a>(a: &'a Value, k: &str) -> Option<&'a str> {
    a.get(k).and_then(|v| v.as_str())
}
fn n(a: &Value, k: &str, d: u64) -> u64 {
    a.get(k).and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|x| x.parse().ok()))).unwrap_or(d)
}
fn b(a: &Value, k: &str, d: bool) -> bool {
    a.get(k).and_then(|v| v.as_bool().or_else(|| v.as_str().map(|x| x == "true" || x == "1"))).unwrap_or(d)
}
fn list_arg(a: &Value, k: &str) -> Vec<String> {
    match a.get(k) {
        Some(Value::Array(v)) => v.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect(),
        Some(Value::String(s)) if !s.is_empty() => s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
        _ => vec![],
    }
}
/// File root: "install" by default; "instance" becomes "instance:<name>" (default name "test").
fn root_of(a: &Value) -> String {
    match s(a, "root").unwrap_or("install") {
        "instance" => format!("instance:{}", s(a, "instance").unwrap_or("test")),
        r => r.to_string(),
    }
}
fn app(root: &Path, a: &Value) -> Res<u32> {
    let v = a.get("app").or_else(|| a.get("appid")).ok_or("missing 'app' (app id or game name)")?;
    actions::resolve_app(root, v)
}
fn opt_app(root: &Path, a: &Value) -> Res<Option<u32>> {
    match a.get("app").or_else(|| a.get("appid")) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => actions::resolve_app(root, v).map(Some),
    }
}

fn vpk_path(root: &Path, a: &Value) -> Res<PathBuf> {
    let p = s(a, "vpk").ok_or("missing 'vpk'")?;
    let pp = Path::new(p);
    if pp.is_absolute() {
        return Ok(pp.to_path_buf());
    }
    let appid = opt_app(root, a)?.ok_or("relative vpk path needs 'app'")?;
    let base = files::root_dir(Some(appid), "install")?;
    files::resolve(&base, p)
}

// ---------------------------------------------------------------- dispatch

pub fn call(name: &str, a: &Value) -> Res<Value> {
    let a = if a.is_null() { &json!({}) } else { a };
    if let Some(t) = catalogue().iter().find(|t| t.name == name) {
        if t.writes && !config::writes_allowed() {
            return Err("ludora is in read-only mode (config allow_writes=false)".into());
        }
    } else {
        return Err(format!("unknown tool '{name}'. Call list_tools / tools/list for the catalogue."));
    }
    let root = steam::steam_root()?;
    match name {
        "status" => actions::status(),
        "list_installed" => actions::list_installed(b(a, "include_tools", false), s(a, "filter")),
        "list_library" => actions::list_library(s(a, "filter"), s(a, "sort").unwrap_or("name"), n(a, "limit", 200) as usize),
        "game_info" => actions::game_info(&root, app(&root, a)?),
        "game_status" => actions::game_status(&root, app(&root, a)?),
        "test_instance_create" => {
            if s(a, "kind") == Some("overlay") {
                let sp: Vec<String> = a.get("swap_prefix").and_then(|v| v.as_array()).map(|v| v.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()).unwrap_or_default();
                crate::instances::create_overlay(&root, app(&root, a)?, s(a, "name").unwrap_or("test"), sp)
            } else {
                crate::instances::create(&root, app(&root, a)?, s(a, "name").unwrap_or("test"), b(a, "allow_copy", false))
            }
        }
        "test_instance_restore" => crate::overlay::restore_app(&root, app(&root, a)?, s(a, "name")),
        "test_instance_launch" => {
            let args: Vec<String> = match a.get("args") {
                Some(Value::Array(v)) => v.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect(),
                Some(Value::String(s)) => s.split_whitespace().map(|x| x.to_string()).collect(),
                _ => vec![],
            };
            crate::instances::launch(&root, app(&root, a)?, s(a, "name").unwrap_or("test"), args, s(a, "config_index").map(|x| x.to_string()), n(a, "wait_seconds", 0).min(120), b(a, "dry_run", false))
        }
        "test_instance_list" => Ok(crate::instances::list(opt_app(&root, a)?)),
        "test_instance_stop" => crate::instances::stop(app(&root, a)?, s(a, "name").unwrap_or("test")),
        "test_instance_delete" => crate::instances::delete(app(&root, a)?, s(a, "name").unwrap_or("test")),
        "mod_guide" => {
            let v = a.get("app").or_else(|| a.get("appid")).ok_or("missing 'app' (app id or game name)")?;
            let (id, hint) = match actions::resolve_app(&root, v) {
                Ok(id) => (id, None),
                Err(e) => {
                    // not installed or owned: find it in the store by name
                    let term = v.as_str().ok_or(e.clone())?;
                    let r = store::search(term, &config::get_str("country", "US"), &config::get_str("language", "english")).map_err(|_| e.clone())?;
                    let first = r["results"].as_array().and_then(|x| x.first()).ok_or(e)?;
                    (first["appid"].as_u64().unwrap_or(0) as u32, first["name"].as_str().map(|s| s.to_string()))
                }
            };
            crate::online::mod_guide(&root, id, hint, b(a, "refresh", false))
        }
        "engine_guide" => crate::online::engine_guide(s(a, "engine")),
        "launch_game" => {
            let args: Vec<String> = match a.get("args") {
                Some(Value::Array(v)) => v.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect(),
                Some(Value::String(s)) => s.split_whitespace().map(|x| x.to_string()).collect(),
                _ => vec![],
            };
            let appid = app(&root, a)?;
            // the real install must be vanilla for a normal launch: take out a leftover overlay
            if !b(a, "dry_run", false) {
                let _ = crate::overlay::restore_app(&root, appid, None);
            }
            actions::launch(&root, LaunchReq {
                appid,
                args,
                mode: s(a, "mode").unwrap_or("steam").to_string(),
                config_index: a.get("config_index").map(|v| v.as_str().map(|s| s.to_string()).unwrap_or_else(|| v.to_string())),
                wait_seconds: n(a, "wait_seconds", 0).min(120),
                dry_run: b(a, "dry_run", false),
                base: None,
            })
        }
        "stop_game" => actions::stop_game(&root, app(&root, a)?),
        "client_action" => actions::steam_action(&root, s(a, "action").ok_or("missing 'action'")?, opt_app(&root, a)?, b(a, "dry_run", false)),
        "workshop_items" => actions::workshop_items(&root, app(&root, a)?, b(a, "with_titles", true), s(a, "filter"), n(a, "limit", 100) as usize),
        "workshop_upload" => {
            let data_rel = |p: &str| -> Res<PathBuf> { if Path::new(p).is_absolute() { Ok(PathBuf::from(p)) } else { files::resolve(&files::data_dir(), p) } };
            crate::workshop::upload(&root, crate::workshop::UploadReq {
                appid: app(&root, a)?,
                item_id: a.get("item_id").and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))),
                content_dir: data_rel(s(a, "content_dir").ok_or("missing 'content_dir'")?)?,
                title: s(a, "title").map(|x| x.to_string()),
                description: s(a, "description").map(|x| x.to_string()),
                preview: match s(a, "preview") { Some(p) => Some(data_rel(p)?), None => None },
                tags: list_arg(a, "tags"),
                change_note: s(a, "change_note").unwrap_or("Uploaded by Ludora").to_string(),
                visibility: s(a, "visibility").unwrap_or("private").to_string(),
                dry_run: b(a, "dry_run", false),
            })
        }
        "workshop_download" => crate::workshop::download(&root, app(&root, a)?, a.get("item_id").and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))).ok_or("missing 'item_id'")?),
        "workshop_my_uploads" => Ok(crate::workshop::my_uploads(opt_app(&root, a)?)),
        "weapon_skin_template" => {
            let menu = std::env::current_exe().map_err(|e| e.to_string())?.parent().map(|d| d.join("ludora-menu.exe")).filter(|p| p.is_file()).ok_or("ludora-menu.exe not found next to ludora.exe")?;
            let o = std::process::Command::new(menu).args(["--skin-template", s(a, "weapon").ok_or("missing 'weapon'")?]).output().map_err(|e| e.to_string())?;
            let v: Value = serde_json::from_slice(&o.stdout).map_err(|_| String::from_utf8_lossy(&o.stdout).to_string())?;
            if let Some(e) = v.get("error").and_then(|e| e.as_str()) {
                return Err(e.to_string());
            }
            Ok(v)
        }
        "game_console" => {
            let cmds: Vec<String> = match a.get("commands") {
                Some(Value::Array(v)) => v.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect(),
                Some(Value::String(s)) => s.split(';').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
                _ => return Err("missing 'commands'".into()),
            };
            let out = crate::vconsole::run(n(a, "port", 29000) as u16, &cmds, n(a, "wait_ms", 1500))?;
            Ok(json!({"sent": cmds, "output_lines": out.len(), "output": out}))
        }
        "game_logs" => game_logs(&root, app(&root, a)?, n(a, "tail_lines", 80) as usize),
        "files_list" => {
            let base = files::root_dir(opt_app(&root, a)?, &root_of(a))?;
            files::list(&base, s(a, "path").unwrap_or(""), n(a, "depth", 1) as usize, s(a, "pattern"), n(a, "limit", 300) as usize)
        }
        "files_read" => {
            let base = files::root_dir(opt_app(&root, a)?, &root_of(a))?;
            files::read(&base, s(a, "path").ok_or("missing 'path'")?, s(a, "encoding").unwrap_or("auto"), n(a, "start_line", 1) as usize,
                n(a, "max_lines", 400) as usize, a.get("tail_lines").and_then(|v| v.as_u64()).map(|v| v as usize), n(a, "max_bytes", 200_000) as usize)
        }
        "files_search" => {
            let base = files::root_dir(opt_app(&root, a)?, &root_of(a))?;
            files::search(&base, s(a, "path").unwrap_or(""), s(a, "regex").ok_or("missing 'regex'")?, s(a, "file_glob"), n(a, "max_results", 100) as usize, b(a, "ignore_case", true))
        }
        "files_write" => files::write(files::WriteReq {
            appid: opt_app(&root, a)?,
            root: &root_of(a),
            path: s(a, "path").ok_or("missing 'path'")?,
            content: s(a, "content"),
            content_base64: s(a, "content_base64"),
            source_path: s(a, "source_path"),
            append: b(a, "append", false),
        }),
        "files_delete" => files::delete(opt_app(&root, a)?, &root_of(a), s(a, "path").ok_or("missing 'path'")?),
        "mod_backups" => Ok(files::backups(opt_app(&root, a)?)),
        "mod_restore" => files::restore(opt_app(&root, a)?, s(a, "path")),
        "vpk_list" => {
            if a.get("vpk").is_none() {
                let appid = app(&root, a)?;
                let base = files::root_dir(Some(appid), "install")?;
                let mut found = Vec::new();
                for e in walkdir::WalkDir::new(&base).max_depth(5).into_iter().flatten() {
                    let n = e.file_name().to_string_lossy().to_lowercase();
                    if n.ends_with(".vpk") && (n.ends_with("_dir.vpk") || !n.chars().rev().skip(4).take(3).all(|c| c.is_ascii_digit())) {
                        let rel = e.path().strip_prefix(&base).unwrap().to_string_lossy().replace('\\', "/");
                        found.push(json!({"vpk": rel, "size": e.metadata().map(|m| steam::human_size(m.len())).ok()}));
                    }
                }
                return Ok(json!({"appid": appid, "install": base, "count": found.len(), "archives": found, "hint": "call vpk_list again with vpk=<path> to see the files inside"}));
            }
            let v = vpk::Vpk::open(&vpk_path(&root, a)?)?;
            Ok(vpk::list(&v, s(a, "filter"), n(a, "offset", 0) as usize, n(a, "limit", 300) as usize))
        }
        "vpk_extract" => vpk_extract(&root, a),
        "vpk_pack" => vpk_pack(&root, a),
        "store_search" => {
            let tags = list_arg(a, "tags");
            let (cc, lang) = (config::get_str("country", "US"), config::get_str("language", "english"));
            if tags.is_empty() && a.get("sort").is_none() && a.get("max_price").is_none() {
                return store::search(s(a, "term").ok_or("give 'term' and/or 'tags'")?, &cc, &lang);
            }
            let (ids, unknown) = store::tag_ids_from_names(&tags)?;
            if !unknown.is_empty() {
                return Err(format!("unknown tags: {} (see list_tags)", unknown.join(", ")));
            }
            let all = store::popular_tags()?;
            let (total, mut rows) = store::search_tags(&ids, s(a, "term"), s(a, "sort").unwrap_or("relevance"), a.get("max_price").and_then(|v| v.as_u64()), n(a, "count", 25).min(100) as usize, &cc, &lang)?;
            rows.truncate(n(a, "count", 25) as usize);
            for r in rows.iter_mut() {
                let t: Vec<String> = r["_tags"].as_array().map(|x| x.iter().filter_map(|v| v.as_u64()).take(6).map(|id| store::tag_name(&all, id)).collect()).unwrap_or_default();
                r.as_object_mut().unwrap().remove("_tags");
                r["tags"] = json!(t);
            }
            Ok(json!({"term": s(a, "term"), "tags": tags, "total_matches": total, "count": rows.len(), "results": rows}))
        }
        "store_browse" => store::browse(s(a, "list").unwrap_or("top_sellers"), &config::get_str("country", "US"), &config::get_str("language", "english")),
        "recommend_games" => crate::recommend::recommend(&root, crate::recommend::Req {
            based_on: match a.get("based_on") { None | Some(Value::Null) => None, Some(v) => Some(actions::resolve_app(&root, v)?) },
            tags: list_arg(a, "tags"),
            count: n(a, "count", 15).min(50) as usize,
            max_price: a.get("max_price").and_then(|v| v.as_u64()),
            include_owned: b(a, "include_owned", false),
            cc: &config::get_str("country", "US"),
            lang: &config::get_str("language", "english"),
        }),
        "list_tags" => {
            let f = s(a, "filter").map(|x| x.to_lowercase());
            let t: Vec<String> = store::popular_tags()?.into_iter().map(|(_, n)| n).filter(|n| f.as_ref().map(|f| n.to_lowercase().contains(f)).unwrap_or(true)).collect();
            Ok(json!({"count": t.len(), "tags": t}))
        }
        "store_details" => store::details(app(&root, a)?, &config::get_str("country", "US"), &config::get_str("language", "english")),
        "set_launch_options" => actions::set_launch_options(&root, app(&root, a)?, s(a, "options").ok_or("missing 'options'")?),
        "config_get" => Ok(json!({
            "settings": config::redacted(&config::load()),
            "available": config::KEYS.iter().map(|(k, d)| json!({"key": k, "description": d})).collect::<Vec<_>>(),
            "file": files::data_dir().join("config.json"),
        })),
        "config_set" => config::set(s(a, "key").ok_or("missing 'key'")?, s(a, "value").unwrap_or("")),
        _ => unreachable!(),
    }
}

fn vpk_extract(root: &Path, a: &Value) -> Res<Value> {
    let path = vpk_path(root, a)?;
    let v = vpk::Vpk::open(&path)?;
    let wanted: Vec<&vpk::Entry> = if let Some(list) = a.get("files").and_then(|f| f.as_array()) {
        let mut out = Vec::new();
        for f in list.iter().filter_map(|x| x.as_str()) {
            out.push(v.find(f).ok_or(format!("'{f}' is not in {}", path.display()))?);
        }
        out
    } else if let Some(f) = s(a, "filter") {
        v.entries.iter().filter(|e| vpk::matches(Some(f), &e.path)).collect()
    } else {
        return Err("give 'files' or 'filter'".into());
    };
    if b(a, "inline", false) {
        let e = wanted.first().ok_or("no file matched")?;
        let data = v.read(e)?;
        if data.iter().take(4096).any(|&x| x == 0) {
            return Err(format!("{} is binary; extract it to disk instead", e.path));
        }
        let text = String::from_utf8_lossy(&data[..data.len().min(300_000)]).into_owned();
        return Ok(json!({"path": e.path, "size": data.len(), "content": text}));
    }
    let max = n(a, "max_files", 5000) as usize;
    let vname = path.file_name().unwrap().to_string_lossy().replace("_dir.vpk", "").replace(".vpk", "").replace(".gma", "");
    let tag = opt_app(root, a)?.map(|x| x.to_string()).unwrap_or_else(|| "vpk".into());
    let dest = files::data_dir().join("extracted").join(tag).join(vname);
    let mut written = 0usize;
    let mut bytes = 0u64;
    for e in wanted.iter().take(max) {
        let data = v.read(e)?;
        let out = files::resolve(&dest, &e.path)?;
        std::fs::create_dir_all(out.parent().unwrap()).map_err(|er| er.to_string())?;
        std::fs::write(&out, &data).map_err(|er| er.to_string())?;
        written += 1;
        bytes += data.len() as u64;
    }
    Ok(json!({"extracted_to": dest, "files": written, "bytes": bytes, "skipped_over_limit": wanted.len().saturating_sub(max),
              "hint": "read them with files_read root=data path=extracted/..."}))
}

fn vpk_pack(root: &Path, a: &Value) -> Res<Value> {
    let src = s(a, "source_dir").ok_or("missing 'source_dir'")?;
    let srcp = if Path::new(src).is_absolute() { PathBuf::from(src) } else { files::resolve(&files::data_dir(), src)? };
    let out = s(a, "output").ok_or("missing 'output'")?;
    let appid = opt_app(root, a)?;
    if Path::new(out).is_absolute() || appid.is_none() {
        let outp = if Path::new(out).is_absolute() { PathBuf::from(out) } else { files::resolve(&files::data_dir(), out)? };
        return vpk::pack(&srcp, &outp);
    }
    // build in the data folder, then install with backup tracking
    let tmp = files::data_dir().join("packs").join(format!("{}-{}.vpk", appid.unwrap(), steam::now_unix()));
    let mut info = vpk::pack(&srcp, &tmp)?;
    let pack_root = if a.get("instance").is_some() { format!("instance:{}", s(a, "instance").unwrap_or("test")) } else { "install".to_string() };
    let w = files::write(files::WriteReq { appid, root: &pack_root, path: out, content: None, content_base64: None, source_path: Some(&tmp.to_string_lossy()), append: false })?;
    info["installed"] = w;
    Ok(info)
}

fn game_logs(root: &Path, appid: u32, tail: usize) -> Res<Value> {
    let inst = actions::installed(root, appid).ok_or(format!("app {appid} is not installed"))?;
    let base = inst.install_path();
    let mut cands: Vec<PathBuf> = Vec::new();
    for e in walkdir::WalkDir::new(&base).max_depth(4).into_iter().flatten() {
        if !e.file_type().is_file() {
            continue;
        }
        let n = e.file_name().to_string_lossy().to_lowercase();
        if n == "console.log" || n == "player.log" || n == "logoutput.log" || n == "latest.log" || n.ends_with(".mdmp") || (n.ends_with(".log") && e.depth() <= 3) {
            cands.push(e.path().to_path_buf());
        }
    }
    let logs = files::data_dir().join("logs");
    if let Ok(rd) = std::fs::read_dir(&logs) {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with(&format!("{appid}-")) {
                cands.push(e.path());
            }
        }
    }
    // Unity: %USERPROFILE%/AppData/LocalLow/<company>/<product>/Player.log
    if let Some(home) = std::env::var_os("USERPROFILE") {
        let ll = PathBuf::from(home).join("AppData").join("LocalLow");
        let norm = |x: &str| x.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
        let gname = norm(&inst.name);
        if let Ok(companies) = std::fs::read_dir(&ll) {
            for c in companies.flatten() {
                if let Ok(prods) = std::fs::read_dir(c.path()) {
                    for p in prods.flatten() {
                        let pn = norm(&p.file_name().to_string_lossy());
                        if !pn.is_empty() && (pn == gname || gname.starts_with(&pn) || pn.starts_with(&gname)) {
                            for f in ["Player.log", "Player-prev.log"] {
                                if p.path().join(f).is_file() {
                                    cands.push(p.path().join(f));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    let mut items: Vec<(PathBuf, std::time::SystemTime, u64)> = cands
        .into_iter()
        .filter_map(|p| std::fs::metadata(&p).ok().map(|m| (p, m.modified().unwrap_or(std::time::UNIX_EPOCH), m.len())))
        .collect();
    items.sort_by(|a, b| b.1.cmp(&a.1));
    let list: Vec<Value> = items
        .iter()
        .take(20)
        .map(|(p, t, l)| json!({"path": p, "size": steam::human_size(*l), "modified": t.duration_since(std::time::UNIX_EPOCH).ok().map(|d| steam::fmt_unix(d.as_secs()))}))
        .collect();
    let newest = items.iter().find(|(p, _, _)| !p.to_string_lossy().ends_with(".mdmp"));
    let tail_v = newest.and_then(|(p, _, _)| {
        let parent = p.parent()?;
        files::read(parent, &p.file_name()?.to_string_lossy(), "text", 1, 0, Some(tail), 200_000).ok()
    });
    Ok(json!({
        "appid": appid,
        "logs": list,
        "newest_tail": tail_v,
        "hint": if list.is_empty() { Some("No logs found. Source games need -condebug; direct launches (launch_game mode=direct) always write a log.") } else { None },
    }))
}
