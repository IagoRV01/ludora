# steamai architecture (read before changing code)

Single Rust binary, `source/` (crate `steamai`). Build with `scripts/build.ps1`: cargo's target-dir is `debug/cargo` (see `source/.cargo/config.toml`), and the exe gets copied to `target/steamai.exe`.

## Modules (`source/src`)

| File | Role |
|---|---|
| `main.rs` | CLI: `mcp`, `serve`, `tools`, `call`, and `<tool> [app] [k=v]` shortcuts plus aliases. Always prints JSON. |
| `tools.rs` | **The tool catalogue.** Each tool has a name, description, JSON schema and `writes` flag, and `call()` dispatches it. MCP, HTTP and CLI all go through here. To add a tool, add a `Tool` entry plus a `match` arm. |
| `mcp.rs` | MCP over stdio: newline-delimited JSON-RPC 2.0. initialize echoes the client's protocolVersion; tools/list, tools/call (text + structuredContent), ping. Notifications get no reply. |
| `http.rs` | Tiny HTTP/1.1 server bound to 127.0.0.1. `GET /tools`, `POST/GET /call/<tool>`. Rejects foreign `Origin` headers. |
| `steam.rs` | Read-only Steam state: root path (env `STEAMAI_STEAM_PATH`, then HKCU `SteamPath`, then HKLM, then defaults; Linux/mac paths too), `libraryfolders.vdf`, `appmanifest_*.acf`, `loginusers.vdf`, registry `ActiveProcess\ActiveUser` (signed-in account id) / `RunningAppID` / `Apps\<id>`, `userdata/<acct>/config/localconfig.vdf` (playtime, LaunchOptions), `userdata/<acct>/config/librarycache/*.json` (library ≈ owned apps, achievements), and the binary `appcache/appinfo.vdf` (names, types, launch configs, developers). appinfo is cached in memory and reloaded when its mtime changes. |
| `vdf.rs` | Text KeyValues parser/writer (`Kv`, keeps duplicate keys, case-insensitive `get`) and binary KV parser (appinfo v27/v28/v29; v29 keys come from a string table at the offset in the header). |
| `actions.rs` | App resolution by id or name, status, installed/library lists, `game_info`, process scan (sysinfo, by exe path under the install folder), launch (`steam.exe -applaunch` or direct exe with `SteamAppId`/`SteamGameId` env + log capture), Steam URI actions (`steam://install/..` passed to steam.exe), workshop (`appworkshop_<id>.acf`), and launch options (edits localconfig.vdf, only while Steam is closed, with a backup). |
| `engine.rs` | Engine detection by file names (depth 4, at most 20k entries), plus modding hints per engine. Order matters: specific engines come before generic ones. |
| `files.rs` | Sandboxed file ops. `resolve()` normalizes paths lexically and refuses escapes, including absolute paths outside the root. Backups: `steamai-data/backups/<appid>/index.json` maps `root:relpath` to `{kind: modified|created, backup, created_dir}`. Only the first original is kept, so restore returns to vanilla. |
| `vpk.rs` | VPK v1/v2 reader (multi-part `_NNN.vpk`, preload bytes, archive 0x7fff = data inside the _dir file), single-file VPK v1 writer, Garry's Mod `.gma` reader (archive 0xfffe = absolute offsets), and the glob matcher used everywhere. |
| `store.rs` | Public endpoints: storesearch, appdetails, GetPublishedFileDetails (Workshop titles), and the optional GetOwnedGames that needs the user's Web API key. |
| `config.rs` | `steamai-data/config.json`: webapi_key, country, language, allow_writes. |

## Data locations
- `steamai-data/` next to the exe (override with env `STEAMAI_HOME`). Nothing goes to the registry or AppData.
- Tests: `cargo test` covers the VDF roundtrip, dates, path sandbox and VPK pack/read roundtrip.

## Facts learned the hard way
- On the dev machine, appinfo.vdf is v29 (magic `0x07564429`).
- `RunningAppID` in the registry is 0 when nothing runs. Process scanning is the reliable check.
- When `-applaunch` gets extra args, Steam may show a one-time "allow launch arguments" dialog. Direct mode avoids it.
- `steam://install` and `steam://uninstall` always show a confirmation dialog in Steam.
- Steam rewrites localconfig.vdf on exit, so launch-option edits only stick while Steam is closed.
- Some Workshop .gma files have `required content` lists only when the format version is > 1.

## Testing without disturbing the user
Use `dry_run=true` for launch_game and steam_action. Don't launch games during automated tests: they open windows. Test writes with `files_write` + `mod_restore` on a harmless path (for example `cstrike/custom/steamai_test/...`). Restore deletes the folders it created.
