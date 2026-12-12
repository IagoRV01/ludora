# Ludora architecture (read before changing code)

## Scope rule (do not break)
Ludora is **games only**: library, store discovery, recommendations, launching, modding. Never add tools or
`client_action` URIs for profile, friends, chat, support, community market, wallet, account settings or
client settings, and never expose login names (`AccountName`) or account config files. Never add uninstalling.
The `steam` file root is READ-ONLY and every file tool goes through `files::private_reason()`, which hides
`config/`, `ssfn*`, `userdata/*/config` and `userdata/*/7`, `friends/`, `dumps/`, `appcache/{stats,httpcache,avatarcache}`,
htmlcache/cookies and the account/session logs, for every root (the C: library sits inside the Steam folder). The project name avoids the "Steam" brand: keep it that way (nominative mentions such
as "works with the Steam client" are fine, plus the trademark notice in the READMEs).

Single Rust binary, `source/` (crate `ludora`). Build with `scripts/build.ps1`: cargo's target-dir is `debug/cargo` (see `source/.cargo/config.toml`), and the exe gets copied to `target/ludora.exe`.

## Modules (`source/src`)

| File | Role |
|---|---|
| `main.rs` | CLI: `mcp`, `serve`, `tools`, `call`, and `<tool> [app] [k=v]` shortcuts plus aliases. Always prints JSON. |
| `tools.rs` | **The tool catalogue.** Each tool has a name, description, JSON schema and `writes` flag, and `call()` dispatches it. MCP, HTTP and CLI all go through here. To add a tool, add a `Tool` entry plus a `match` arm. |
| `mcp.rs` | MCP over stdio: newline-delimited JSON-RPC 2.0. initialize echoes the client's protocolVersion; tools/list, tools/call (text + structuredContent), ping. Notifications get no reply. |
| `http.rs` | Tiny HTTP/1.1 server bound to 127.0.0.1. `GET /tools`, `POST/GET /call/<tool>`. Rejects foreign `Origin` headers. |
| `steam.rs` | Read-only Steam state: root path (env `LUDORA_STEAM_PATH`, then HKCU `SteamPath`, then HKLM, then defaults; Linux/mac paths too), `libraryfolders.vdf`, `appmanifest_*.acf`, `loginusers.vdf`, registry `ActiveProcess\ActiveUser` (signed-in account id) / `RunningAppID` / `Apps\<id>`, `userdata/<acct>/config/localconfig.vdf` (playtime, LaunchOptions), `userdata/<acct>/config/librarycache/*.json` (library ≈ owned apps, achievements), and the binary `appcache/appinfo.vdf` (names, types, launch configs, developers). appinfo is cached in memory and reloaded when its mtime changes. |
| `vdf.rs` | Text KeyValues parser/writer (`Kv`, keeps duplicate keys, case-insensitive `get`) and binary KV parser (appinfo v27/v28/v29; v29 keys come from a string table at the offset in the header). |
| `actions.rs` | App resolution by id or name, status, installed/library lists, `game_info`, process scan (sysinfo, by exe path under the install folder), launch (`steam.exe -applaunch` or direct exe with `SteamAppId`/`SteamGameId` env + log capture), Steam URI actions (`steam://install/..` passed to steam.exe), workshop (`appworkshop_<id>.acf`), and launch options (edits localconfig.vdf, only while Steam is closed, with a backup). |
| `engine.rs` | Engine detection by file names (depth 4, at most 20k entries), plus modding hints per engine. Order matters: specific engines come before generic ones. |
| `files.rs` | Sandboxed file ops. `resolve()` normalizes paths lexically and refuses escapes, including absolute paths outside the root. Backups: `ludora-data/backups/<appid>/index.json` maps `root:relpath` to `{kind: modified|created, backup, created_dir}`. Only the first original is kept, so restore returns to vanilla. |
| `vpk.rs` | VPK v1/v2 reader (multi-part `_NNN.vpk`, preload bytes, archive 0x7fff = data inside the _dir file), single-file VPK v1 writer, Garry's Mod `.gma` reader (archive 0xfffe = absolute offsets), and the glob matcher used everywhere. |
| `store.rs` | Public endpoints: storesearch, appdetails, featuredcategories (`store_browse`), tagdata/populartags (tag names, cached), the search results page `search/results/?infinite=1` (JSON wrapper around HTML rows, parsed with regex: appid, title, price, review %, release date, tag ids; it ignores count < 25, so we truncate), GetPublishedFileDetails (Workshop titles), and the optional GetOwnedGames that needs the user's Web API key. |
| `recommend.rs` | `recommend_games`: builds a tag profile from `common/store_tags` in the local appinfo of played games (type game, ≥1 h, weight ln(hours), generic tags down-weighted), queries store search with pairs of the top tags sorted by reviews, drops owned games and anything with <70 % positive or <200 reviews, and scores by tag weight × review² × log(review count). |
| `kb.rs` + `data/engines.json` | Built-in modding knowledge base (compiled in with include_str!): 30 engines, each with local_ids (matches `engine::detect`, Unity as `unity:mono` / `unity:il2cpp`), aliases (match PCGamingWiki/Wikidata engine names, longest alias wins; tested in kb.rs), steps, scripting, formats, tools with URLs, hubs, online warning and a starter mod, plus `games` notes per app id. Extend the JSON, not the code. |
| `online.rs` | `mod_guide` / `engine_guide`. PCGamingWiki: `api/appid.php?appid=N` redirects to the page (Cargo queries are forbidden for anonymous users), then `action=parse&prop=wikitext`; the parser reads Infobox rows (engine/developer/publisher), the `{{API}}` and `{{Middleware}}` templates (anti-cheat!), `Standard table/row` launch options, `Game data/config|saves` paths, and modding / essential-improvement sections, with `clean()` turning wikitext into text. Wikidata: SPARQL on P1733 (Steam app id), P408 engine, P277 language. Thunderstore community list (cached). Everything is cached 14 days in `ludora-data/knowledge/<appid>.json`. The engine decision: local detection if it isn't "unknown", else the first online name that maps to the KB, else generic_native. |
| `workshop.rs` | `workshop_upload` / `workshop_my_uploads`. Loads the target game's `steam_api64.dll` with libloading in a child process (`ludora __workshop_worker <job.json>`, env SteamAppId) and uses the flat Steamworks API: SteamAPI_InitFlat (fallback SteamAPI_Init), versioned accessors `SteamAPI_SteamUGC_vNNN` / `SteamAPI_SteamUtils_vNNN` (probed), CreateItem (call result 3403, struct {i32, u64, bool}), StartItemUpdate, SetItemTitle/Description/Content/Preview/Visibility/Tags, SubmitItemUpdate (3404, {i32, bool, u64}), polled with RunCallbacks + IsAPICallCompleted/GetAPICallResult. Visibility is always private (2): the owner decided that friends (1), unlisted (3) and public (0) are refused. Uploads are recorded in `ludora-data/workshop_uploads.json`. Never relax the private-only rule. |
| `vconsole.rs` | Source 2 VConsole client (the protocol vconsole2.exe uses), on 127.0.0.1:29000, which only exists when the game runs with `-tools`. 12-byte header {type[4], version u32 BE, length u16 BE (whole packet), handle u16 BE}. Commands are `CMND` + version 0x00D40000 + cmd\0. Output arrives as `PRNT`, with the text at offset 12+28. Used by the `game_console` tool and the menu. |
| `menu/` (bin `ludora-menu`) | Native overlay: winit 0.30 + wgpu 24 (Vulkan only: the wgpu-hal 24 DX12 backend fails to build against gpu-allocator here, so default-features are off) + fontdue (Segoe UI from Windows). `gfx.rs`: one pipeline with SDF rounded rects + glyph atlas, and `capture()` renders offscreen to PNG (`ludora-menu --screenshot out.png`, no window shown; hidden windows get no WM_PAINT, so capture mode draws from about_to_wait). `main.rs`: a global INS hotkey (RegisterHotKey on its own thread → EventLoopProxy); a worker thread that scans cs2.exe every 1.5 s (args `-tools`, `-addon X`), keeps the VConsole connection and queues commands; and the mod discovery (models under game/csgo_addons/*/models, Ludora cfgs). It reuses vdf.rs/steam.rs/vconsole.rs through #[path]. The UI is Spanish. |
| `config.rs` | `ludora-data/config.json`: webapi_key, country, language, allow_writes. |

## Data locations
- `ludora-data/` next to the exe (override with env `LUDORA_HOME`). Nothing goes to the registry or AppData.
- Tests: `cargo test` covers the VDF roundtrip, dates, path sandbox and VPK pack/read roundtrip.

## Facts learned the hard way
- On the dev machine, appinfo.vdf is v29 (magic `0x07564429`).
- `RunningAppID` in the registry is 0 when nothing runs. Process scanning is the reliable check.
- When `-applaunch` gets extra args, Steam may show a one-time "allow launch arguments" dialog. Direct mode avoids it.
- `steam://install` and `steam://uninstall` always show a confirmation dialog in Steam.
- Steam rewrites localconfig.vdf on exit, so launch-option edits only stick while Steam is closed.
- Some Workshop .gma files have `required content` lists only when the format version is > 1.

## Example pipeline: model conversion (docs/examples)
`scripts/blender_puro_to_cs2.py` (portable Blender in tools/, SourceIO + Blender Source Tools addons in `tools/blender/portable/scripts/addons`) retargets a Source 1 ValveBiped model onto the CS2 agent skeleton taken from a decompiled stock agent DMX, then exports DMX 9/22 ModelDoc (clear `scene.vs.material_path`, which the DMX import fills with the SAS folder). `scripts/make_puro_vmdl.py` derives the .vmdl from the decompiled `ctm_sas.vmdl` (it removes AnimationList, morphs and gloves). Compile with `game/bin/win64/resourcecompiler.exe -i <content .vmdl>`. Verify by exporting the compiled `.vmdl_c` to glb with `tools/vrf/Source2Viewer-CLI.exe --gltf_export_format glb` and rendering it with `scripts/blender_render_glb.py`. `scripts/ludora_capture.py` makes the redacted terminal captures.

## Testing without disturbing the user
Use `dry_run=true` for launch_game and client_action. Don't launch games during automated tests: they open windows. Test writes with `files_write` + `mod_restore` on a harmless path (for example `cstrike/custom/ludora_test/...`). Restore deletes the folders it created.
