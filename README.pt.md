# Ludora

[English](README.md) · [Español](README.es.md) · **Português**

**Sua biblioteca de jogos do PC, feita para agentes de IA.** O Ludora é um único executável nativo. Ele dá ao Claude, Codex, Gemini/Antigravity, Qwen e outros agentes de IA ferramentas limpas e estruturadas para trabalhar com os seus jogos instalados. Os agentes podem buscar e recomendar jogos, abri-los, ler e alterar os arquivos deles (com backup automático e opção de desfazer) e trabalhar com os VPK do Source e os arquivos do Garry's Mod. Tudo volta em JSON, então ninguém precisa interpretar capturas de tela.

Os launchers de jogos são feitos para pessoas: janelas, botões e páginas web. Um agente que quer criar mods para Left 4 Dead 2 ou testar um addon de Counter-Strike: Source precisa brigar com essa interface. O Ludora lê direto os dados locais do launcher e oferece:

- **Servidor MCP** (`ludora mcp`) para Claude Code / Desktop, OpenAI Codex, Gemini CLI / Antigravity, Cursor, LM Studio, Qwen-Agent...
- **API HTTP local** (`ludora serve`), para que modelos locais sem MCP (Qwen no Ollama, scripts) usem com chamadas de função comuns
- **CLI em JSON** (`ludora info "left 4 dead 2"`)

## Só jogos, de propósito

O Ludora cobre **só jogos**: sua biblioteca, explorar a loja, recomendações, abrir jogos e criar mods. Editar o perfil, amigos, chat, chamados de suporte, o mercado da comunidade, a carteira e as configurações da conta ficam **de fora de propósito**: nenhuma ferramenta chega neles. Os agentes também nunca veem o seu nome de login.

Os agentes podem **ler** toda a pasta da Steam (manifestos, appcache, Workshop, logs), mas o Ludora sempre esconde os arquivos de login, sessão, perfil, amigos e cookies, seja qual for o caminho pedido. A pasta da Steam é somente leitura e **nenhuma ferramenta consegue desinstalar jogos**.

## Sua conta

O Ludora usa o cliente Steam que já está conectado no seu PC: a mesma conta, as mesmas bibliotecas e os mesmos jogos instalados. Ele **nunca lida com senhas**. Se ninguém estiver conectado, `client_action start` abre o cliente e você entra uma vez, como sempre. Para ter a lista exata de jogos comprados, você pode adicionar a sua própria chave da Web API (`config_set webapi_key ...`). Sem ela, o Ludora usa o cache local da biblioteca do cliente.

## Guia de mods com informações da internet

Peça a um agente "um mod para GTA V" e a primeira coisa que ele faz é chamar `mod_guide`. Para qualquer jogo, instalado ou não, comprado ou não, ele devolve:

- **A engine**, detectada nos arquivos do jogo e conferida com o **PCGamingWiki** e o **Wikidata** (GTA V → RAGE, Skyrim → Creation Engine, Palworld → Unreal Engine 5, Terraria → XNA/FNA...).
- **Como se fazem mods para essa engine**, a partir de uma base de conhecimento embutida com 30 engines e notas para jogos populares: os passos, a linguagem de script, os formatos de arquivo e as ferramentas com link (Script Hook V e OpenIV para RAGE, BepInEx e Harmony para Unity, UE4SS e FModel para Unreal, Creation Kit e SKSE para os jogos da Bethesda...).
- **O que o PCGamingWiki diz do jogo**: as seções de mods e melhorias essenciais, os mods e ferramentas que ele cita, opções de inicialização, API gráfica, middleware, **anti-cheat** (BattlEye, VAC, EAC...) e os caminhos de configuração e de saves.
- As **pastas de mods concretas neste PC**, comunidades (Workshop, Thunderstore, Nexus, ModDB) e **próximos passos** usando as ferramentas do Ludora.

Os dados da internet ficam em cache por 14 dias. `engine_guide` explica uma engine específica.

## Salvar mods na Workshop (em privado)

Se o PC desligar, o trabalho de um agente não deveria se perder. `workshop_upload` guarda a pasta de um mod na Workshop da Steam pela API oficial do Steamworks, usando o cliente Steam que já está conectado no seu PC. Ele **sempre envia como privado**: só para amigos, não listado e público são recusados. Uma pessoa de verdade revisa o item na página da Workshop e o torna público por lá. `workshop_my_uploads` lista o que foi enviado para o agente poder atualizar depois (`item_id`). `dry_run` confere se a conta pode enviar conteúdo para aquele jogo, sem criar nada.

## Instâncias de teste para qualquer jogo

`test_instance_create` cria uma **cópia descartável de qualquer jogo instalado** para testar mods sem nunca mexer na instalação real. A cópia é feita com *hardlinks*, então não ocupa espaço extra e fica pronta em segundos: um Counter-Strike 2 completo de 68,8 GB levou 1,4 s e ocupou 1 MB. Os arquivos de configuração e de texto são cópias de verdade, para o jogo não conseguir reescrever os originais. As ferramentas de arquivos do Ludora quebram o link antes de escrever numa instância (`files_write root=instance`), então o arquivo original nunca muda. `test_instance_launch` abre o jogo a partir da cópia com o App ID da Steam, `test_instance_stop` fecha e `test_instance_delete` apaga a cópia; o jogo real fica exatamente como estava. O menu do INS lista todas as instâncias e pode abri-las.

## Menu de mods para pessoas (INS)

Os mods de Counter-Strike 2 são sempre testados pelo **menu de mods do Ludora** (`target/ludora-menu.exe`). Ele abre sozinho quando o CS2 é aberto para testar mods (a partir de uma instância de teste ou com `-tools`), e o **INS** mostra ou esconde o menu de qualquer lugar, mesmo com o jogo na frente. O botão **×** (ou «Cerrar Ludora menu») fecha tudo. Nunca roda mais de uma cópia: uma nova substitui a anterior de forma limpa, e ele também fecha sozinho quando o CS2 fecha. Existe um modo experimental que desenha o menu dentro do jogo (`--ingame`, um painel `point_worldtext` flutuante), mas o CS2 ainda não o mostra de forma confiável.

Ele também tem **skins de armas**: você escolhe uma arma (AK-47, M4A4, M4A1-S, AWP, Desert Eagle, USP-S, Glock-18 e mais 9) e uma skin, e aperta «Aplicar skin». A arma aparece na sua mão com essa skin, só dentro da instância de teste. As skins vêm das cores do Ludora, de pastas locais (um `skin.json` e uma textura) e de itens da Workshop baixados, seus ou de outras pessoas: `workshop_download` baixa qualquer item e `workshop_upload` envia os seus como privados. `weapon_skin_template` exporta o molde de textura de uma arma para uma IA ou uma pessoa pintar uma skin.

![Skins de armas no menu](docs/examples/13_menu_skins.png)
![AWP com a skin Ludora Neon no CS2](docs/examples/14_cs2_awp_skin.png)

### Detalhes

No Counter-Strike 2, aperte **INS no meio da partida** e o menu do Ludora abre **dentro do jogo**. Quem desenha é o próprio CS2, como texto do HUD, sem injetar nada, e você navega com as setas, aplica com Enter e fecha com INS. `target/ludora-menu.exe` faz isso funcionar em segundo plano; ao abrir uma instância de teste do CS2 ele inicia sozinho. Por baixo, a tecla INS fica ligada a uma mensagem de console que o Ludora lê, e as setas só ficam ligadas enquanto o menu está aberto. Com `--window` ele funciona como a janela nativa externa (Rust + GPU, com elementos próprios) que o INS abre de qualquer lugar. Ele lista os mods instalados do jogo (no CS2: cada modelo dos seus addons locais e os `.cfg` do Ludora) para testar um por um. Ao escolher um modelo você já fica com ele (nos agentes padrão de CT e T). Ele é instalado só numa instância de teste do CS2, que o menu cria e abre para você. Também tem controles de câmera (primeira/terceira pessoa, distância, altura, ângulo, vista de frente) e de partida (bots, aquecimento, noclip, reiniciar), e um botão que abre o CS2 em modo de testes (Workshop Tools, `-insecure` e o addon do mod). Ele conversa com o jogo pelo console local do modo ferramentas e mostra o que o jogo responde. Os agentes têm o mesmo console com a ferramenta `game_console`.

![Menu do Ludora](docs/examples/11_menu.png)

## Veja funcionando

Em [docs/examples](docs/examples/README.pt.md) há capturas reais de uma IA transformando o Puro de *Changed* em um modelo de jogador do Counter-Strike 2, com câmera em terceira pessoa, usando o Ludora passo a passo.

## Ferramentas (40)

| Área | Ferramentas |
|---|---|
| Visão geral | `status`, `list_installed`, `list_library`, `game_info`, `game_status` |
| Saber modar | `mod_guide` (engine + como modar, com fontes da internet), `engine_guide` |
| Descobrir | `store_search` (por nome, tags, preço e ordem), `store_browse` (mais vendidos, lançamentos, promoções, em breve), `recommend_games` (pelo seu tempo de jogo, parecidos com um jogo ou por tags), `list_tags`, `store_details` |
| Jogar | `launch_game` (pelo cliente, ou `direct` salvando um log), `stop_game`, `set_launch_options`, `game_console` (console ao vivo no modo ferramentas) |
| Cliente | `client_action`: instalar, verificar, páginas da loja/biblioteca/Workshop, propriedades, downloads, iniciar (na bandeja), fechar (sem desinstalar) |
| Mods | `files_list/read/search/write/delete` (limitadas às pastas do jogo), `mod_backups`, `mod_restore` (desfaz cada mudança) |
| Instâncias de teste | `test_instance_create`, `test_instance_launch`, `test_instance_list`, `test_instance_stop`, `test_instance_delete` |
| Arquivos | `vpk_list`, `vpk_extract`, `vpk_pack` (VPK v1/v2 do Source, .gma do Garry's Mod) |
| Conteúdo da comunidade | `workshop_items` (itens do Workshop baixados, com título), `workshop_upload` (privado), `workshop_my_uploads`, `game_logs` |

`game_info` detecta a engine (Source, Source 2, GoldSrc, Unity Mono/IL2CPP, Unreal 1-5, Godot, GameMaker, Ren'Py, RPG Maker, LÖVE, Creation, RAGE, XNA/FNA, BeamNG, Prism3D, Electron, Java). Ele devolve um guia de mods: onde os mods ficam, opções de inicialização úteis, ferramentas e onde estão os logs.

Você pode indicar um jogo pelo app id (`550`) ou pelo nome (`"left 4 dead 2"`, `"terraria"`).

## Começando (Windows)

Você precisa do Rust (toolchain MSVC) e do cliente Steam instalado.

```powershell
scripts\build.ps1                       # compila target\ludora.exe
target\ludora.exe status
target\ludora.exe recommend count=10
scripts\user\connect-ai.ps1             # mostra a configuração MCP para cada cliente de IA
scripts\user\connect-ai.ps1 -Claude     # registra no Claude Code
```

O código também encontra o cliente no Linux e no macOS, mas nesses sistemas ele não foi testado.

## Segurança

- As ferramentas de arquivos não saem da pasta escolhida (a instalação do jogo, os itens do Workshop, os dados do jogo em userdata, sourcemods, a pasta da Steam em somente leitura ou a pasta de dados do Ludora). Os arquivos de login, sessão, perfil, amigos e cookies ficam sempre escondidos.
- Na primeira vez que o Ludora mexe em um arquivo, ele guarda o original. `mod_restore` devolve os originais e apaga os arquivos que os mods adicionaram.
- `config_set allow_writes false` ativa o modo somente leitura.
- A API HTTP só escuta em 127.0.0.1 e recusa requisições de navegador vindas de outros sites.
- Os agentes recebem um lembrete para não usar mods em partidas online com VAC ou anti-cheat (use `-insecure` e servidores locais).
- O Ludora guarda os dados dele ao lado do executável, em `ludora-data/`. Ele não escreve nada no registro nem no AppData.

Documentação: [guia para agentes](docs/AGENT_GUIDE.pt.md) · [arquitetura](docs/ARCHITECTURE.md) (em inglês) · referência das ferramentas: rode `ludora tools`.

## Licença e marcas

MIT. O Ludora é um projeto independente. Ele não é afiliado à Valve Corporation, nem endossado ou patrocinado por ela. Steam e o logotipo da Steam são marcas da Valve Corporation. O Ludora só lê os dados que o cliente oficial guarda no seu próprio computador e usa endpoints públicos da loja.
