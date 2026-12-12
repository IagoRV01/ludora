# steamai: Steam for AI agents

> **ES:** Una versión de Steam hecha para IAs. Usa la sesión de Steam que ya tienes iniciada en tu PC y les da a Claude, Codex, Gemini/Antigravity, Qwen o cualquier otra IA herramientas limpias para ver tu biblioteca, abrir juegos, leer y modificar sus archivos (con copia de seguridad automática y vuelta atrás) y abrir los VPK de Source y los .gma de Garry's Mod. Sale en JSON, sin pantallas que haya que leer.

Steam is built for people: windows, buttons and web views. An agent that wants to mod Left 4 Dead 2 or test a Counter-Strike: Source addon has to work through screenshots. **steamai** is a single native executable that exposes your local Steam client as structured tools:

- **MCP server** (`steamai mcp`) for Claude Code / Desktop, OpenAI Codex, Gemini CLI / Antigravity, Cursor, LM Studio, Qwen-Agent...
- **Local HTTP API** (`steamai serve`), so local models without MCP (Qwen on Ollama, scripts) can use it through plain function calling
- **CLI with JSON output** (`steamai info "left 4 dead 2"`)

## Your Steam account

steamai **never handles passwords**. It uses the Steam client that is already signed in on your PC: the same account, libraries and installed games. If nobody is signed in, `steam_action start` opens Steam and you sign in once yourself, as usual. For the exact owned-games list you can add your own Web API key (`config_set webapi_key ...`). Without one, steamai uses the Steam client's local library cache.

## What agents get (25 tools)

| Area | Tools |
|---|---|
| Overview | `steam_status`, `list_installed`, `list_library`, `game_info`, `game_status` |
| Play | `launch_game` (through Steam, or `direct` with a captured log), `stop_game`, `set_launch_options` |
| Steam client | `steam_action`: install, uninstall, validate, store/library/workshop pages, start (tray), shutdown... |
| Modding | `files_list/read/search/write/delete` (sandboxed to the game's folders), `mod_backups`, `mod_restore` (undo every change) |
| Archives | `vpk_list`, `vpk_extract`, `vpk_pack` (Source VPK v1/v2, Garry's Mod .gma) |
| Community | `workshop_items` (downloaded Workshop items with titles), `game_logs` |
| Store | `store_search`, `store_details` |

`game_info` detects the engine (Source, Source 2, GoldSrc, Unity Mono/IL2CPP, Unreal 1-5, Godot, GameMaker, Ren'Py, RPG Maker, LÖVE, Creation, RAGE, XNA/FNA, BeamNG, Prism3D, Electron, Java) and returns a modding guide: where mods go, useful launch options, tools and log files.

Every tool accepts a game as an app id (`550`) or as a name (`"left 4 dead 2"`, `"terraria"`).

## Quick start

```powershell
scripts\build.ps1                       # builds target\steamai.exe
target\steamai.exe status
target\steamai.exe games
scripts\user\connect-ai.ps1             # prints the MCP config for every AI client
scripts\user\connect-ai.ps1 -Claude     # registers it in Claude Code
```

## Safety model

- File tools cannot leave the selected root (the game's install, Workshop, userdata, sourcemods or steamai's data folder).
- The first time steamai touches a file, it backs up the original. `mod_restore` puts originals back and removes files that mods added.
- `config_set allow_writes false` turns on read-only mode.
- The HTTP API listens on 127.0.0.1 only and rejects cross-origin browser requests.
- Agents get a reminder to keep mods away from VAC or anti-cheat online play (use `-insecure` and local servers).

steamai keeps its data (config, backups, logs, extractions) next to the executable in `steamai-data/`. It writes nothing to the registry and nothing to AppData.

Docs for contributors and agents: [docs/](docs/).
