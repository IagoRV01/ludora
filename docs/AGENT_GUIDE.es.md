# Usar Ludora como agente de IA

[English](AGENT_GUIDE.md) · **Español** · [Português](AGENT_GUIDE.pt.md)

Alcance: **solo juegos**. Biblioteca, explorar la tienda, recomendaciones, abrir juegos y crear mods. El perfil, los amigos, el chat, el soporte, el mercado, el monedero y los ajustes de la cuenta no están disponibles, así que no los busques.

**¿Te piden un mod? Llama primero a `mod_guide app=<juego>`.** Te dice el motor (por los archivos locales y por PCGamingWiki y Wikidata), cómo se hacen mods para él, qué herramientas usar, dónde van los mods en este PC, si hay antitrampas y los próximos pasos. También funciona con juegos que no están instalados.

1. `status`: si el cliente está abierto, si hay alguien con la sesión iniciada y qué juego se está ejecutando.
2. `list_installed` (o `list_library` para todo lo comprado) para encontrar un juego.
3. `game_info app=<id o nombre>`: carpeta de instalación, configuraciones de lanzamiento, motor y dónde van los mods.

## Encontrar juegos
- `recommend_games`: recomendaciones personales según los juegos más jugados. Usa `based_on=<juego>` para "juegos como X" y `tags=["Co-op","Zombies"]` para un tema. Cada resultado indica qué etiquetas coinciden.
- `store_search term=... tags=[...] sort=reviews max_price=10`, y también `store_browse list=specials|top_sellers|new_releases|coming_soon`.
- `list_tags filter=mod` muestra los nombres de etiqueta válidos (las etiquetas de la tienda están en inglés, por ejemplo "Moddable" o "Level Editor").
- `store_details app=<id>` da la descripción, los géneros, el precio y los requisitos.

## Ciclo típico de mods (ejemplo: addon VScript para Left 4 Dead 2)
1. `game_info app="left 4 dead 2"` devuelve el motor `source`, `mod_paths` con `left4dead2/addons` y `content_archives`.
2. `vpk_list app=550 vpk=left4dead2/pak01_dir.vpk filter=scripts/vscripts/*.nut` muestra los scripts originales.
3. `vpk_extract ... files=[...] inline=true` lee uno. Sin `inline`, los archivos van a `ludora-data/extracted`.
4. Escribe el addon en la carpeta de datos de Ludora: `files_write root=data path=mods/mimod/addoninfo.txt content=...` y los scripts.
5. `vpk_pack app=550 source_dir=mods/mimod output=left4dead2/addons/mimod.vpk` lo instala, con copia de seguridad.
6. `launch_game app=550 args=["-console","-condebug","-insecure","+map","c1m1_hotel"]` y después `game_logs app=550`.
7. Deshacerlo todo: `mod_restore app=550`.

## Reglas
- Skins de CS2: `weapon_skin_template weapon=ak47` da la textura con el mapa UV para pintar; guarda `color.png` + `skin.json` en `ludora-data/skins/<nombre>/` (files_write root=data) y la persona la prueba en el menú de mods (Skins de armas). Compártela con `workshop_upload` (privado); descarga las tuyas o las de otros con `workshop_download`.
- Para mods arriesgados, usa una instancia de pruebas: `test_instance_create app=<id>` (copia con hardlinks, segundos, sin ocupar disco), instala en ella con `files_write root=instance`, ábrela con `test_instance_launch` y bórrala al acabar. La instalación real nunca cambia.
- Probar en directo: abre CS2 con `-tools -insecure -addon <addon>` (launch_game mode=direct) y luego `game_console commands=["sv_cheats 1","setmodel models/x/x.vmdl","thirdperson"]` devuelve lo que imprimió la consola. La persona puede hacer lo mismo con el menú de Ludora (INS).
- Guarda tu trabajo: `workshop_upload app=<id> content_dir=<carpeta> title=...` lo guarda en la Workshop como objeto privado (nunca público; lo publica la persona). Actualízalo después con el `item_id` de `workshop_my_uploads`.
- Los juegos que solo arrancan desde su carpeta real a través de Steam (Proton en Linux, launchers externos como el de Rockstar) no pueden ejecutarse desde una instancia de enlaces duros: usa una instancia **overlay**. `test_instance_create app=<id> name=mods kind=overlay swap_prefix=["drive_c/users/steamuser/Documents/<partidas del juego>"]` guarda solo los archivos del mod (en su `files/`, escritos con `files_write root=instance`); `test_instance_launch` los mete en la instalación, arranca el juego por Steam y un vigilante los saca al cerrarlo, así que el botón Jugar de Steam sigue siendo vanilla. `test_instance_restore` termina una sesión interrumpida (cuelgue, reinicio).
- Los juegos se pueden nombrar por id o por nombre. Si un nombre es ambiguo, el error lista los candidatos.
- Las herramientas de archivos están limitadas a una carpeta raíz: `install`, `workshop`, `userdata` (solo la carpeta de ese juego), `sourcemods`, `steam` (solo lectura; los archivos de inicio de sesión, perfil, amigos y cookies están ocultos), `data`.
- Con Ludora no se pueden desinstalar juegos.
- `client_action validate` restaura los archivos del juego y borra los mods manuales de la carpeta de instalación.
- `set_launch_options` solo funciona con el cliente cerrado. Si no, pasa los argumentos en `args` a `launch_game`.
- Nunca modifiques juegos con VAC o antitrampas para jugar online. Prueba sin conexión (`-insecure`, servidores locales).
- Ludora nunca pide credenciales. Si no hay nadie con la sesión iniciada, pide a la persona que inicie sesión en la ventana del cliente.

Lista completa de herramientas con sus esquemas JSON: `ludora tools` (o `tools/list` por MCP, o `GET /tools` por HTTP).
