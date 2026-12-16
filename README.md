# Ludora

**English** · [Español](README.es.md) · [Português](README.pt.md)

**Your PC game library, built for AI agents.** Ludora is a single native executable that gives Claude, Codex, Gemini/Antigravity, Qwen and other AI agents clean, structured tools for your installed games. Agents can find and recommend games, open them, read and change their files (with automatic backup and undo), and work with Source VPK and Garry's Mod archives. Everything comes back as JSON, so nobody has to read screenshots.

Game launchers are designed for people: windows, buttons and web views. An agent that wants to mod Left 4 Dead 2 or test a Counter-Strike: Source addon has to fight that UI. Ludora reads the launcher's local data directly and offers:

- **MCP server** (`ludora mcp`) for Claude Code / Desktop, OpenAI Codex, Gemini CLI / Antigravity, Cursor, LM Studio, Qwen-Agent...
- **Local HTTP API** (`ludora serve`), so local models without MCP (Qwen on Ollama, scripts) can use it through plain function calling
- **JSON CLI** (`ludora info "left 4 dead 2"`)

## Games only, by design

Ludora covers **games only**: your library, store discovery, recommendations, launching and modding. Profile editing, friends, chat, support tickets, the community market, wallet and account settings are **deliberately left out**. No tool can reach them. Agents also never see login names.

Agents can **read** the whole Steam folder (manifests, appcache, Workshop, logs), but Ludora always hides login, session, profile, friends and cookie files, whatever path is requested. The Steam folder is read-only, and **no tool can uninstall games**.

## Your account

Ludora works with the Steam client already signed in on your PC: the same account, libraries and installed games. It **never handles passwords**. If nobody is signed in, `client_action start` opens the client and you sign in once yourself, as usual. For the exact owned-games list you can add your own Web API key (`config_set webapi_key ...`). Without one, Ludora uses the client's local library cache.

## Mod guide with knowledge from the internet

Ask an agent for "a mod for GTA V" and it calls `mod_guide` first. For any game, installed or not, owned or not, it returns:

- **The engine**, detected from the game's files and cross-checked with **PCGamingWiki** and **Wikidata** (GTA V → RAGE, Skyrim → Creation Engine, Palworld → Unreal Engine 5, Terraria → XNA/FNA...).
- **How mods are made for that engine**, from a built-in knowledge base of 30 engines plus notes for popular games: the steps, the scripting language, file formats, and tools with links (Script Hook V and OpenIV for RAGE, BepInEx and Harmony for Unity, UE4SS and FModel for Unreal, the Creation Kit and SKSE for Bethesda games...).
- **What PCGamingWiki says about the game**: its modding and essential-improvement sections, the mods and tools it lists, launch options, graphics API, middleware, **anti-cheat** (BattlEye, VAC, EAC...), and config and save paths.
- The concrete **mod folders on this PC**, community hubs (Workshop, Thunderstore, Nexus, ModDB) and **next steps** that use Ludora's own tools.

Online data is cached for 14 days. `engine_guide` explains a single engine.

## Save mods to the Workshop (private)

If the PC is turned off, an agent's work shouldn't be lost. `workshop_upload` stores a mod folder on the Steam Workshop through the official Steamworks API, using the Steam client already signed in on your PC. It **always uploads as private**: friends-only, unlisted and public are refused. A real person reviews the item on its Workshop page and makes it public there. `workshop_my_uploads` lists what was uploaded so the agent can update it later (`item_id`). `dry_run` checks that the account can upload for that game without creating anything.

## Test instances for any game

`test_instance_create` makes a **disposable copy of any installed game** for trying mods without ever touching the real install. The copy is built from hardlinks, so it takes no extra disk space and is created in seconds: a full 68.8 GB Counter-Strike 2 took 1.4 s and 1 MB. Config and text files are real copies, so the game can't rewrite the originals. Ludora's file tools break the link before writing into an instance (`files_write root=instance`), so the original file is never changed. `test_instance_launch` starts the game from the copy with its Steam App ID, `test_instance_stop` closes it, and `test_instance_delete` throws it away; the real game stays exactly as it was. The INS menu lists every instance and can open it.

## Mod menu for people (INS)

Counter-Strike 2 mods are always tested through the **Ludora mod menu** (`target/ludora-menu.exe`). It starts automatically when CS2 is opened for mod testing (from a test instance or with `-tools`), and **INS** shows or hides it from anywhere, even with the game in front. Its **×** button (or «Cerrar Ludora menu») closes it completely. Only one copy ever runs: a new one replaces the old one cleanly, and it also exits by itself when CS2 closes. An experimental mode draws the menu inside the game (`--ingame`, a floating `point_worldtext` panel), but CS2 does not show it reliably yet.

It also has **weapon skins**: choose a weapon (AK-47, M4A4, M4A1-S, AWP, Desert Eagle, USP-S, Glock-18 and 9 more) and a skin, and press «Aplicar skin». You get the weapon in your hand with the skin, inside the test instance only. Skins come from Ludora's colour presets, from local skin folders (a `skin.json` + a UV texture) and from downloaded Workshop items, yours or other people's: `workshop_download` fetches any item and `workshop_upload` shares yours as a private item. `weapon_skin_template` exports a weapon's texture layout so an AI or a person can paint a skin.

![Weapon skins in the menu](docs/examples/13_menu_skins.png)
![AWP with the Ludora Neon skin in CS2](docs/examples/14_cs2_awp_skin.png)

### Details

In Counter-Strike 2, press **INS during a match** and the Ludora menu opens **inside the game**. CS2 draws it as HUD text, nothing is injected into the game, and you move with the arrows, apply with Enter and close with INS. `target/ludora-menu.exe` runs it in the background; opening a CS2 test instance starts it automatically. Under the hood the INS key is bound to a console message that Ludora reads, and the arrows are bound only while the menu is open. With `--window` it runs instead as the external native window (Rust + GPU, its own widgets) that INS toggles from anywhere. It lists the mods installed for the game (CS2: every model in your local addons, plus Ludora's `.cfg` files) so you can try them one by one. Choosing a model makes you wear it right away (CT and T default agents), installed only in a test instance of CS2, which the menu creates and opens for you. It also has camera controls (first/third person, distance, height, angle, front view) and match controls (bots, warm-up, noclip, restart), and a button that opens CS2 in test mode (Workshop Tools, `-insecure`, the mod's addon). It talks to the game through CS2's local tools console and shows what the game answers. Agents get the same console with the `game_console` tool.

![Ludora menu](docs/examples/11_menu.png)

## See it working

[docs/examples](docs/examples/README.md) has real captures of an AI turning Puro from *Changed* into a Counter-Strike 2 player model with a third-person camera, using Ludora step by step.

## Tools (40)

| Area | Tools |
|---|---|
| Overview | `status`, `list_installed`, `list_library`, `game_info`, `game_status` |
| Mod knowledge | `mod_guide` (engine + how to mod it, using online sources), `engine_guide` |
| Discover | `store_search` (by name, tags, price, sort), `store_browse` (top sellers, new, specials, coming soon), `recommend_games` (from your playtime, similar to a game, or by tags), `list_tags`, `store_details` |
| Play | `launch_game` (through the client, or `direct` with a captured log), `stop_game`, `set_launch_options`, `game_console` (live console in tools mode) |
| Client | `client_action`: install, validate, store/library/workshop pages, properties, downloads, start (tray), shutdown (no uninstall) |
| Modding | `files_list/read/search/write/delete` (sandboxed to the game's folders), `mod_backups`, `mod_restore` (undo every change) |
| Test instances | `test_instance_create`, `test_instance_launch`, `test_instance_list`, `test_instance_stop`, `test_instance_delete` |
| Archives | `vpk_list`, `vpk_extract`, `vpk_pack` (Source VPK v1/v2, Garry's Mod .gma) |
| Community content | `workshop_items` (downloaded Workshop items with titles), `workshop_upload` (private), `workshop_my_uploads`, `game_logs` |

`game_info` detects the engine (Source, Source 2, GoldSrc, Unity Mono/IL2CPP, Unreal 1-5, Godot, GameMaker, Ren'Py, RPG Maker, LÖVE, Creation, RAGE, XNA/FNA, BeamNG, Prism3D, Electron, Java). It returns a modding guide with where mods go, useful launch options, tools and log files.

You can name a game by its app id (`550`) or by its name (`"left 4 dead 2"`, `"terraria"`).

## Quick start (Windows)

Requires Rust (MSVC toolchain) and an installed Steam client.

```powershell
scripts\build.ps1                       # builds target\ludora.exe
target\ludora.exe status
target\ludora.exe recommend count=10
scripts\user\connect-ai.ps1             # prints the MCP config for every AI client
scripts\user\connect-ai.ps1 -Claude     # registers it in Claude Code
```

The code also finds the client on Linux and macOS. Linux is tested on Bazzite with Proton games (process detection, overlay instances); macOS is untested.

## Safety

- File tools cannot leave the selected root (the game's install, Workshop items, the game's userdata, sourcemods, the Steam folder read-only, or Ludora's data folder). Login, session, profile, friends and cookie files are always hidden.
- The first time Ludora touches a file, it backs up the original. `mod_restore` puts originals back and removes files that mods added.
- `config_set allow_writes false` turns on read-only mode.
- The HTTP API listens on 127.0.0.1 only and rejects cross-origin browser requests.
- Agents get a reminder to keep mods away from VAC or anti-cheat online play (use `-insecure` and local servers).
- Ludora keeps its data next to the executable in `ludora-data/`. It writes nothing to the registry and nothing to AppData.

Docs: [agent guide](docs/AGENT_GUIDE.md) · [architecture](docs/ARCHITECTURE.md) · tool reference: run `ludora tools`.

## License and trademarks

MIT. Ludora is an independent project. It is not affiliated with, endorsed by or sponsored by Valve Corporation. Steam and the Steam logo are trademarks of Valve Corporation. Ludora only reads the data the official client stores on your own computer and uses public store endpoints.
