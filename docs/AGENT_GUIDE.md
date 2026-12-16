# Using Ludora as an AI agent

**English** · [Español](AGENT_GUIDE.es.md) · [Português](AGENT_GUIDE.pt.md)

Scope: **games only**. Library, store discovery, recommendations, launching and modding. Profile, friends, chat, support, market, wallet and account settings are not available, so don't look for them.

**Asked for a mod? Call `mod_guide app=<game>` first.** It tells you the engine (from local files plus PCGamingWiki and Wikidata), how mods are made for it, which tools to use, where mods go on this PC, the anti-cheat situation and next steps. It works for games that aren't installed too.

1. `status`: is the client running, is someone signed in, which game is running.
2. `list_installed` (or `list_library` for everything owned) to find a game.
3. `game_info app=<id or name>`: install folder, launch configs, engine, and where mods go.

## Finding games
- `recommend_games`: personal picks based on the user's most played games. Use `based_on=<game>` for "games like X" and `tags=["Co-op","Zombies"]` for a theme. Each result lists the tags that matched.
- `store_search term=... tags=[...] sort=reviews max_price=10`, plus `store_browse list=specials|top_sellers|new_releases|coming_soon`.
- `list_tags filter=mod` shows valid tag names (for example "Moddable" or "Level Editor").
- `store_details app=<id>` has the description, genres, price and requirements.

## Typical modding loop (example: Left 4 Dead 2 VScript addon)
1. `game_info app="left 4 dead 2"` returns engine `source`, `mod_paths` with `left4dead2/addons`, and `content_archives`.
2. `vpk_list app=550 vpk=left4dead2/pak01_dir.vpk filter=scripts/vscripts/*.nut` shows the stock scripts.
3. `vpk_extract ... files=[...] inline=true` reads one of them. Without `inline`, files go to `ludora-data/extracted`.
4. Write the addon in Ludora's data folder: `files_write root=data path=mods/mymod/addoninfo.txt content=...` plus the scripts.
5. `vpk_pack app=550 source_dir=mods/mymod output=left4dead2/addons/mymod.vpk` installs it with backup tracking.
6. `launch_game app=550 args=["-console","-condebug","-insecure","+map","c1m1_hotel"]`, then `game_logs app=550`.
7. Undo everything: `mod_restore app=550`.

## Rules
- CS2 skins: `weapon_skin_template weapon=ak47` gives the UV texture to paint; save `color.png` + `skin.json` in `ludora-data/skins/<name>/` (files_write root=data) and the person tries it in the mod menu (Skins de armas). Share with `workshop_upload` (private); fetch yours or others' with `workshop_download`.
- Prefer a test instance for risky mods: `test_instance_create app=<id>` (hardlink copy, seconds, no disk), install into it with `files_write root=instance`, run it with `test_instance_launch`, delete it when done. The real install never changes.
- Test live: start CS2 with `-tools -insecure -addon <addon>` (launch_game mode=direct), then `game_console commands=["sv_cheats 1","setmodel models/x/x.vmdl","thirdperson"]` returns what the console printed. The human can do the same with the Ludora menu (INS).
- Save your work: `workshop_upload app=<id> content_dir=<folder> title=...` stores it on the Workshop as a private item (never public; the human publishes it). Update it later with `item_id` from `workshop_my_uploads`.
- Games that only start from their real folder through Steam (Proton on Linux, external launchers such as Rockstar's) can't run from a hardlink instance: use an **overlay** instance. `test_instance_create app=<id> name=mods kind=overlay swap_prefix=["drive_c/users/steamuser/Documents/<game saves>"]` keeps only the mod files (in its `files/`, written with `files_write root=instance`); `test_instance_launch` moves them into the install, starts the game through Steam and a watcher takes them out once it closes, so Steam's Play button stays vanilla. `test_instance_restore` finishes an interrupted session (crash, reboot).
- Games can be named by id or name. Ambiguous names return an error that lists the candidates.
- File tools are sandboxed per root: `install`, `workshop`, `userdata` (this game's folder only), `sourcemods`, `steam` (read-only; login, profile, friends and cookie files are hidden), `data`.
- Games cannot be uninstalled through Ludora.
- `client_action validate` restores the game's files and wipes manual mods in the install folder.
- `set_launch_options` only works while the client is closed. Otherwise pass `args` to `launch_game`.
- Never modify VAC or anti-cheat games for online play. Test offline (`-insecure`, local servers).
- Ludora never asks for credentials. If nobody is signed in, ask the human to sign in in the client window.

Full tool list with JSON schemas: `ludora tools` (or MCP `tools/list`, or HTTP `GET /tools`).
