# Ludora

[English](README.md) · **Español** · [Português](README.pt.md)

**Tu biblioteca de juegos del PC, pensada para agentes de IA.** Ludora es un único ejecutable nativo. Da a Claude, Codex, Gemini/Antigravity, Qwen y otros agentes de IA herramientas limpias y estructuradas para trabajar con tus juegos instalados. Pueden buscar y recomendar juegos, abrirlos, leer y modificar sus archivos (con copia de seguridad automática y vuelta atrás) y trabajar con los VPK de Source y los archivos de Garry's Mod. Todo sale en JSON, así que nadie tiene que interpretar capturas de pantalla.

Los lanzadores de juegos están diseñados para personas: ventanas, botones y vistas web. Un agente que quiere modear Left 4 Dead 2 o probar un addon de Counter-Strike: Source tiene que pelearse con esa interfaz. Ludora lee directamente los datos locales del lanzador y ofrece:

- **Servidor MCP** (`ludora mcp`) para Claude Code / Desktop, OpenAI Codex, Gemini CLI / Antigravity, Cursor, LM Studio, Qwen-Agent...
- **API HTTP local** (`ludora serve`), para que los modelos locales sin MCP (Qwen en Ollama, scripts) lo usen con llamadas a funciones normales
- **CLI en JSON** (`ludora info "left 4 dead 2"`)

## Solo juegos, a propósito

Ludora cubre **solo juegos**: tu biblioteca, explorar la tienda, recomendaciones, abrir juegos y crear mods. Editar el perfil, amigos, chat, tickets de soporte, el mercado de la comunidad, el monedero y los ajustes de la cuenta quedan **fuera a propósito**: ninguna herramienta llega a ellos. Los agentes tampoco ven nunca tu nombre de inicio de sesión.

Los agentes pueden **leer** toda la carpeta de Steam (manifiestos, appcache, Workshop, logs), pero Ludora siempre oculta los archivos de inicio de sesión, sesión, perfil, amigos y cookies, pidan la ruta que pidan. La carpeta de Steam es de solo lectura y **ninguna herramienta puede desinstalar juegos**.

## Tu cuenta

Ludora usa el cliente de Steam que ya tienes iniciado en tu PC: la misma cuenta, las mismas bibliotecas y los mismos juegos instalados. **Nunca toca contraseñas.** Si no hay nadie con la sesión iniciada, `client_action start` abre el cliente y tú inicias sesión una vez, como siempre. Para tener la lista exacta de juegos comprados puedes añadir tu propia clave de la Web API (`config_set webapi_key ...`). Sin ella, Ludora usa la caché local de la biblioteca del cliente.

## Guía de mods con información de internet

Pide a un agente "un mod para GTA V" y lo primero que hará es llamar a `mod_guide`. Para cualquier juego, lo tengas instalado o no, y lo hayas comprado o no, devuelve:

- **El motor**, detectado en los archivos del juego y contrastado con **PCGamingWiki** y **Wikidata** (GTA V → RAGE, Skyrim → Creation Engine, Palworld → Unreal Engine 5, Terraria → XNA/FNA...).
- **Cómo se hacen mods para ese motor**, sacado de una base de conocimiento integrada con 30 motores y notas para juegos populares: los pasos, el lenguaje de scripting, los formatos de archivo y las herramientas con enlace (Script Hook V y OpenIV para RAGE, BepInEx y Harmony para Unity, UE4SS y FModel para Unreal, Creation Kit y SKSE para los de Bethesda...).
- **Lo que dice PCGamingWiki del juego**: sus secciones de mods y mejoras esenciales, los mods y herramientas que menciona, opciones de lanzamiento, API gráfica, middleware, **antitrampas** (BattlEye, VAC, EAC...) y rutas de configuración y partidas guardadas.
- Las **carpetas de mods concretas en este PC**, comunidades (Workshop, Thunderstore, Nexus, ModDB) y **próximos pasos** con las herramientas de Ludora.

Los datos de internet se guardan en caché 14 días. `engine_guide` explica un motor concreto.

## Guardar mods en la Workshop (en privado)

Si se apaga el PC, el trabajo de un agente no debería perderse. `workshop_upload` guarda la carpeta de un mod en la Workshop de Steam con la API oficial de Steamworks, usando el cliente de Steam que ya tienes iniciado en tu PC. **Siempre lo sube en privado**: rechaza las opciones de solo amigos, oculto y público. Una persona real revisa el objeto en su página de la Workshop y lo hace público desde ahí. `workshop_my_uploads` lista lo que se ha subido para que el agente pueda actualizarlo después (`item_id`). `dry_run` comprueba que la cuenta puede subir contenido para ese juego, sin crear nada.

## Instancias de pruebas para cualquier juego

`test_instance_create` crea una **copia desechable de cualquier juego instalado** para probar mods sin tocar nunca la instalación real. La copia está hecha con *hardlinks*, así que no ocupa espacio extra y se crea en segundos: un Counter-Strike 2 completo de 68,8 GB tardó 1,4 s y ocupó 1 MB. Los archivos de configuración y de texto son copias reales, para que el juego no pueda reescribir los originales. Las herramientas de archivos de Ludora rompen el enlace antes de escribir en una instancia (`files_write root=instance`), así que el archivo original nunca cambia. `test_instance_launch` abre el juego desde la copia con su App ID de Steam, `test_instance_stop` lo cierra y `test_instance_delete` la borra; el juego real queda exactamente como estaba. El menú de INS lista todas las instancias y puede abrirlas.

## Menú de mods para personas (INS)

Los mods de Counter-Strike 2 se prueban siempre con el **menú de mods de Ludora** (`target/ludora-menu.exe`). Se abre solo al lanzar CS2 para probar mods (desde una instancia de pruebas o con `-tools`), e **INS** lo muestra u oculta desde cualquier sitio, también con el juego delante. Su botón **×** (o «Cerrar Ludora menu») lo cierra del todo. Nunca hay más de una copia: una nueva sustituye a la anterior limpiamente, y además se cierra sola cuando se cierra CS2. Hay un modo experimental que lo dibuja dentro del juego (`--ingame`, un panel `point_worldtext` flotante), pero CS2 todavía no lo muestra de forma fiable.

Además tiene **skins de armas**: eliges un arma (AK-47, M4A4, M4A1-S, AWP, Desert Eagle, USP-S, Glock-18 y 9 más) y una skin, y pulsas «Aplicar skin». El arma te aparece en la mano con esa skin, solo dentro de la instancia de pruebas. Las skins salen de los colores de Ludora, de carpetas locales (un `skin.json` y una textura) y de objetos de la Workshop descargados, tuyos o de otras personas: `workshop_download` descarga cualquier objeto y `workshop_upload` sube los tuyos en privado. `weapon_skin_template` saca la plantilla de textura de un arma para que una IA o una persona pinte una skin.

![Skins de armas en el menú](docs/examples/13_menu_skins.png)
![AWP con la skin Ludora Neon en CS2](docs/examples/14_cs2_awp_skin.png)

### Detalles

En Counter-Strike 2, pulsa **INS en plena partida** y el menú de Ludora se abre **dentro del juego**. Lo dibuja el propio CS2 como texto del HUD, sin inyectar nada, y se maneja con las flechas, Enter para aplicar e INS para cerrar. `target/ludora-menu.exe` lo hace funcionar en segundo plano; al abrir una instancia de pruebas de CS2 se arranca solo. Por dentro, la tecla INS está asignada a un mensaje de consola que Ludora lee, y las flechas solo se asignan mientras el menú está abierto. Con `--window` funciona en su lugar como ventana nativa externa (Rust + GPU, con sus propios elementos) que INS abre desde cualquier sitio. Lista los mods instalados del juego (en CS2: cada modelo de tus addons locales y los `.cfg` de Ludora) para probarlos uno a uno. Al elegir un modelo te lo pones al momento (en las agentes por defecto de CT y T). Se instala solo en una instancia de pruebas de CS2, que el menú crea y abre por ti. También tiene controles de cámara (primera/tercera persona, distancia, altura, ángulo, vista de frente) y de partida (bots, calentamiento, noclip, reiniciar), y un botón que abre CS2 en modo pruebas (Workshop Tools, `-insecure` y el addon del mod). Habla con el juego por la consola local del modo herramientas y muestra lo que responde. Los agentes tienen la misma consola con la herramienta `game_console`.

![Menú de Ludora](docs/examples/11_menu.png)

## Verlo en acción

En [docs/examples](docs/examples/README.es.md) hay capturas reales de una IA convirtiendo a Puro de *Changed* en un modelo de jugador de Counter-Strike 2, con cámara en tercera persona, usando Ludora paso a paso.

## Herramientas (40)

| Área | Herramientas |
|---|---|
| Resumen | `status`, `list_installed`, `list_library`, `game_info`, `game_status` |
| Saber modear | `mod_guide` (motor + cómo modearlo, con fuentes de internet), `engine_guide` |
| Descubrir | `store_search` (por nombre, etiquetas, precio y orden), `store_browse` (más vendidos, novedades, ofertas, próximamente), `recommend_games` (según tus horas de juego, parecidos a un juego o por etiquetas), `list_tags`, `store_details` |
| Jugar | `launch_game` (a través del cliente, o `direct` guardando un log), `stop_game`, `set_launch_options`, `game_console` (consola en directo en modo herramientas) |
| Cliente | `client_action`: instalar, verificar, páginas de tienda/biblioteca/Workshop, propiedades, descargas, iniciar (en la bandeja), cerrar (sin desinstalar) |
| Mods | `files_list/read/search/write/delete` (limitados a las carpetas del juego), `mod_backups`, `mod_restore` (deshace cada cambio) |
| Instancias de pruebas | `test_instance_create`, `test_instance_launch`, `test_instance_list`, `test_instance_stop`, `test_instance_delete` |
| Archivos | `vpk_list`, `vpk_extract`, `vpk_pack` (VPK v1/v2 de Source, .gma de Garry's Mod) |
| Contenido de la comunidad | `workshop_items` (objetos del Workshop descargados, con título), `workshop_upload` (privado), `workshop_my_uploads`, `game_logs` |

`game_info` detecta el motor (Source, Source 2, GoldSrc, Unity Mono/IL2CPP, Unreal 1-5, Godot, GameMaker, Ren'Py, RPG Maker, LÖVE, Creation, RAGE, XNA/FNA, BeamNG, Prism3D, Electron, Java). Devuelve una guía para modearlo: dónde van los mods, qué opciones de lanzamiento sirven, qué herramientas usar y dónde están los logs.

Puedes nombrar un juego por su app id (`550`) o por su nombre (`"left 4 dead 2"`, `"terraria"`).

## Empezar (Windows)

Necesitas Rust (toolchain MSVC) y el cliente de Steam instalado.

```powershell
scripts\build.ps1                       # compila target\ludora.exe
target\ludora.exe status
target\ludora.exe recommend count=10
scripts\user\connect-ai.ps1             # muestra la configuración MCP para cada cliente de IA
scripts\user\connect-ai.ps1 -Claude     # lo registra en Claude Code
```

El código también encuentra el cliente en Linux y macOS, pero en esos sistemas no está probado.

## Seguridad

- Las herramientas de archivos no pueden salir de la carpeta elegida (la instalación del juego, los objetos del Workshop, los datos del juego en userdata, sourcemods, la carpeta de Steam en solo lectura o la carpeta de datos de Ludora). Los archivos de inicio de sesión, sesión, perfil, amigos y cookies están siempre ocultos.
- La primera vez que Ludora toca un archivo guarda el original. `mod_restore` devuelve los originales y borra los archivos que añadieron los mods.
- `config_set allow_writes false` activa el modo de solo lectura.
- La API HTTP solo escucha en 127.0.0.1 y rechaza peticiones de navegador que vengan de otros sitios.
- Los agentes reciben un recordatorio para no usar mods en partidas online con VAC o antitrampas (usa `-insecure` y servidores locales).
- Ludora guarda sus datos junto al ejecutable, en `ludora-data/`. No escribe nada en el registro ni en AppData.

Documentación: [guía para agentes](docs/AGENT_GUIDE.es.md) · [arquitectura](docs/ARCHITECTURE.md) (en inglés) · referencia de herramientas: ejecuta `ludora tools`.

## Licencia y marcas

MIT. Ludora es un proyecto independiente. No está afiliado a Valve Corporation, ni respaldado ni patrocinado por ella. Steam y el logotipo de Steam son marcas de Valve Corporation. Ludora solo lee los datos que el cliente oficial guarda en tu propio ordenador y usa endpoints públicos de la tienda.
