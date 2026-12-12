# Ludora en acción

[English](README.md) · **Español** · [Português](README.pt.md)

Capturas reales de una sesión, con los datos personales censurados. Tarea que se le dio a la IA: *"convierte a Puro de Changed en un modelo de jugador de Counter-Strike 2, con cámara en tercera persona"*.

## Qué pasó

1. `mod_guide` identificó CS2 como Source 2 con VAC, así que todas las pruebas son locales (`-insecure`, Workshop Tools).
2. El modelo de Puro se descargó de la Workshop de Garry's Mod (objeto 1515159179) con SteamCMD oficial, de forma anónima; `vpk_list` / `vpk_extract` abrieron el `.gma`.
3. `vpk_list` encontró la agente de serie `agents/models/ctm_sas/ctm_sas.vmdl_c`, y Source 2 Viewer la descompiló para usarla de plantilla (esqueleto, animaciones, cajas de impacto, ragdoll).
4. Blender sin ventana (SourceIO + Blender Source Tools) encajó el esqueleto ValveBiped en el de los agentes de CS2, de 94 huesos (43 huesos emparejados; la cola y las orejas se fusionaron), exportó DMX para ModelDoc, y el propio `resourcecompiler.exe` de CS2 compiló `models/puro/puro.vmdl` sin errores. Scripts: `scripts/blender_puro_to_cs2.py`, `scripts/make_puro_vmdl.py`.
5. `files_write` instaló `cfg/ludora_puro.cfg` (sv_cheats, `setmodel`, `thirdperson`), registrado en `mod_backups`.
6. `workshop_upload` guardó el mod terminado (addon compilado + fuentes + cfg, 4,8 MB) en la Workshop como objeto privado, para que no se pierda aunque se apague el PC. El dueño decide después si lo publica.

### status: si Steam está abierto, quién ha iniciado sesión, bibliotecas

![01_status.png](01_status.png)

### mod_guide: la IA pregunta cómo modear CS2 (motor, aviso de VAC, próximos pasos)

![02_mod_guide_cs2.png](02_mod_guide_cs2.png)

### vpk_list: abre el addon de Garry's Mod con el modelo de Puro

![03_open_gma.png](03_open_gma.png)

### vpk_list: busca la agente de CS2 que sirve de plantilla

![04_find_cs2_agents.png](04_find_cs2_agents.png)

### files_write: instala la configuración de tercera persona (con vuelta atrás)

![05_install_cfg_with_backup.png](05_install_cfg_with_backup.png)

### mod_backups: cada cambio de Ludora, listo para mod_restore

![06_mod_backups.png](06_mod_backups.png)

### launch_game dry_run: cómo se abriría CS2 con el addon

![07_launch_dry_run.png](07_launch_dry_run.png)

### workshop_upload dry_run: la cuenta puede guardar mods en la Workshop (sin crear nada)

![08_workshop_dry_run.png](08_workshop_dry_run.png)

### workshop_upload: el mod terminado guardado en la Workshop como objeto privado

![09_workshop_upload_private.png](09_workshop_upload_private.png)

### workshop_my_uploads: la IA encuentra después su trabajo guardado

![10_workshop_my_uploads.png](10_workshop_my_uploads.png)

### ludora-menu: el menú de INS para personas (mods, cámara, partida, abrir en modo pruebas)

![11_menu.png](11_menu.png)

### ludora-menu: las instancias de pruebas (de cualquier juego) se abren desde el menú de INS

![12_menu_instances.png](12_menu_instances.png)

---

Créditos del modelo: playermodel de Puro de DamKung13 (Workshop de Garry's Mod); Puro y *Changed* son de DragonSnow. El modelo convertido es para uso personal y no se redistribuye aquí.
