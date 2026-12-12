# Ludora in action

**English** · [Español](README.es.md) · [Português](README.pt.md)

Real captures from one session (personal data redacted). Task given to the AI: *"make Puro from Changed a Counter-Strike 2 player model, with a third-person camera"*.

## What happened

1. `mod_guide` identified CS2 as Source 2 with VAC, so all testing stays local (`-insecure`, Workshop Tools).
2. The Puro model came from the Garry's Mod Workshop (item 1515159179) through the official SteamCMD, anonymously; `vpk_list` / `vpk_extract` opened the `.gma`.
3. `vpk_list` found the stock agent `agents/models/ctm_sas/ctm_sas.vmdl_c`; Source 2 Viewer decompiled it as a template (skeleton, animgraph, hitboxes, ragdoll).
4. Headless Blender (SourceIO + Blender Source Tools) fitted the ValveBiped skeleton onto the 94-bone CS2 agent skeleton (43 bones mapped, tail/ears merged), exported DMX for ModelDoc, and CS2's own `resourcecompiler.exe` compiled `models/puro/puro.vmdl` without errors. Scripts: `scripts/blender_puro_to_cs2.py`, `scripts/make_puro_vmdl.py`.
5. `files_write` installed `cfg/ludora_puro.cfg` (sv_cheats, `setmodel`, `thirdperson`), tracked by `mod_backups`.
6. `workshop_upload` saved the finished mod (compiled addon + sources + cfg, 4.8 MB) on the Workshop as a private item, so it survives the PC being turned off. The owner decides later whether to publish it.

### status: is Steam running, who is signed in, libraries

![01_status.png](01_status.png)

### mod_guide: the AI asks how to mod CS2 (engine, VAC warning, next steps)

![02_mod_guide_cs2.png](02_mod_guide_cs2.png)

### vpk_list: opening the Garry's Mod addon with the Puro model

![03_open_gma.png](03_open_gma.png)

### vpk_list: finding the stock CS2 agent to use as a template

![04_find_cs2_agents.png](04_find_cs2_agents.png)

### files_write: installing the third-person config (tracked for undo)

![05_install_cfg_with_backup.png](05_install_cfg_with_backup.png)

### mod_backups: every change Ludora made, ready for mod_restore

![06_mod_backups.png](06_mod_backups.png)

### launch_game dry_run: how CS2 would start with the addon

![07_launch_dry_run.png](07_launch_dry_run.png)

### workshop_upload dry_run: the account can save mods to the Workshop (nothing created)

![08_workshop_dry_run.png](08_workshop_dry_run.png)

### workshop_upload: the finished mod saved to the Workshop as a private item

![09_workshop_upload_private.png](09_workshop_upload_private.png)

### workshop_my_uploads: the AI finds its saved work later

![10_workshop_my_uploads.png](10_workshop_my_uploads.png)

### ludora-menu: the INS menu for people (mods, camera, match, test-mode launch)

![11_menu.png](11_menu.png)

### ludora-menu: test instances (any game) can be opened from the INS menu

![12_menu_instances.png](12_menu_instances.png)

---

Model credits: Puro playermodel by DamKung13 (Garry's Mod Workshop); Puro and *Changed* by DragonSnow. The converted model is for personal use and is not redistributed here.
