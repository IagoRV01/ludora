# Ludora em ação

[English](README.md) · [Español](README.es.md) · **Português**

Capturas reais de uma sessão, com os dados pessoais censurados. Tarefa dada à IA: *"transforme o Puro de Changed em um modelo de jogador do Counter-Strike 2, com câmera em terceira pessoa"*.

## O que aconteceu

1. `mod_guide` identificou o CS2 como Source 2 com VAC, então todos os testes ficam locais (`-insecure`, Workshop Tools).
2. O modelo do Puro veio da Workshop do Garry's Mod (item 1515159179) pelo SteamCMD oficial, de forma anônima; `vpk_list` / `vpk_extract` abriram o `.gma`.
3. `vpk_list` achou o agente padrão `agents/models/ctm_sas/ctm_sas.vmdl_c`, e o Source 2 Viewer o descompilou para servir de modelo (esqueleto, animações, hitboxes, ragdoll).
4. O Blender sem janela (SourceIO + Blender Source Tools) encaixou o esqueleto ValveBiped no esqueleto de 94 ossos dos agentes do CS2 (43 ossos mapeados; cauda e orelhas fundidas), exportou DMX para o ModelDoc, e o próprio `resourcecompiler.exe` do CS2 compilou `models/puro/puro.vmdl` sem erros. Scripts: `scripts/blender_puro_to_cs2.py`, `scripts/make_puro_vmdl.py`.
5. `files_write` instalou `cfg/ludora_puro.cfg` (sv_cheats, `setmodel`, `thirdperson`), registrado em `mod_backups`.
6. `workshop_upload` salvou o mod pronto (addon compilado + fontes + cfg, 4,8 MB) na Workshop como item privado, para não se perder mesmo se o PC desligar. O dono decide depois se publica.

### status: se a Steam está aberta, quem está conectado, bibliotecas

![01_status.png](01_status.png)

### mod_guide: a IA pergunta como modar o CS2 (engine, aviso de VAC, próximos passos)

![02_mod_guide_cs2.png](02_mod_guide_cs2.png)

### vpk_list: abre o addon do Garry's Mod com o modelo do Puro

![03_open_gma.png](03_open_gma.png)

### vpk_list: procura o agente do CS2 que serve de modelo

![04_find_cs2_agents.png](04_find_cs2_agents.png)

### files_write: instala a configuração de terceira pessoa (com desfazer)

![05_install_cfg_with_backup.png](05_install_cfg_with_backup.png)

### mod_backups: cada mudança do Ludora, pronta para mod_restore

![06_mod_backups.png](06_mod_backups.png)

### launch_game dry_run: como o CS2 abriria com o addon

![07_launch_dry_run.png](07_launch_dry_run.png)

### workshop_upload dry_run: a conta pode salvar mods na Workshop (nada criado)

![08_workshop_dry_run.png](08_workshop_dry_run.png)

### workshop_upload: o mod pronto salvo na Workshop como item privado

![09_workshop_upload_private.png](09_workshop_upload_private.png)

### workshop_my_uploads: a IA encontra depois o trabalho salvo

![10_workshop_my_uploads.png](10_workshop_my_uploads.png)

### ludora-menu: o menu do INS para pessoas (mods, câmera, partida, abrir em modo de testes)

![11_menu.png](11_menu.png)

### ludora-menu: as instâncias de teste (de qualquer jogo) abrem pelo menu do INS

![12_menu_instances.png](12_menu_instances.png)

---

Créditos do modelo: playermodel do Puro por DamKung13 (Workshop do Garry's Mod); Puro e *Changed* são da DragonSnow. O modelo convertido é para uso pessoal e não é redistribuído aqui.
