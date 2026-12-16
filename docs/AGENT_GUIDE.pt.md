# Usando o Ludora como agente de IA

[English](AGENT_GUIDE.md) · [Español](AGENT_GUIDE.es.md) · **Português**

Escopo: **só jogos**. Biblioteca, explorar a loja, recomendações, abrir jogos e criar mods. Perfil, amigos, chat, suporte, mercado, carteira e configurações da conta não estão disponíveis, então não procure por eles.

**Pediram um mod? Chame primeiro `mod_guide app=<jogo>`.** Ele diz a engine (pelos arquivos locais e pelo PCGamingWiki e Wikidata), como se fazem mods para ela, quais ferramentas usar, onde os mods ficam neste PC, se tem anti-cheat e os próximos passos. Também funciona com jogos que não estão instalados.

1. `status`: se o cliente está aberto, se tem alguém conectado e qual jogo está rodando.
2. `list_installed` (ou `list_library` para tudo o que foi comprado) para achar um jogo.
3. `game_info app=<id ou nome>`: pasta de instalação, configurações de inicialização, engine e onde os mods ficam.

## Encontrando jogos
- `recommend_games`: recomendações pessoais com base nos jogos mais jogados. Use `based_on=<jogo>` para "jogos como X" e `tags=["Co-op","Zombies"]` para um tema. Cada resultado mostra quais tags bateram.
- `store_search term=... tags=[...] sort=reviews max_price=10`, e também `store_browse list=specials|top_sellers|new_releases|coming_soon`.
- `list_tags filter=mod` mostra os nomes de tag válidos (as tags da loja são em inglês, por exemplo "Moddable" ou "Level Editor").
- `store_details app=<id>` traz a descrição, os gêneros, o preço e os requisitos.

## Ciclo típico de mods (exemplo: addon VScript para Left 4 Dead 2)
1. `game_info app="left 4 dead 2"` retorna a engine `source`, `mod_paths` com `left4dead2/addons` e `content_archives`.
2. `vpk_list app=550 vpk=left4dead2/pak01_dir.vpk filter=scripts/vscripts/*.nut` mostra os scripts originais.
3. `vpk_extract ... files=[...] inline=true` lê um deles. Sem `inline`, os arquivos vão para `ludora-data/extracted`.
4. Escreva o addon na pasta de dados do Ludora: `files_write root=data path=mods/meumod/addoninfo.txt content=...` e os scripts.
5. `vpk_pack app=550 source_dir=mods/meumod output=left4dead2/addons/meumod.vpk` instala o addon, com backup.
6. `launch_game app=550 args=["-console","-condebug","-insecure","+map","c1m1_hotel"]` e depois `game_logs app=550`.
7. Desfazer tudo: `mod_restore app=550`.

## Regras
- Skins do CS2: `weapon_skin_template weapon=ak47` entrega a textura com o mapa UV para pintar; salve `color.png` + `skin.json` em `ludora-data/skins/<nome>/` (files_write root=data) e a pessoa testa no menu de mods (Skins de armas). Compartilhe com `workshop_upload` (privado); baixe as suas ou as de outros com `workshop_download`.
- Para mods arriscados, use uma instância de teste: `test_instance_create app=<id>` (cópia com hardlinks, segundos, sem ocupar disco), instale nela com `files_write root=instance`, abra com `test_instance_launch` e apague no fim. A instalação real nunca muda.
- Testar ao vivo: abra o CS2 com `-tools -insecure -addon <addon>` (launch_game mode=direct) e depois `game_console commands=["sv_cheats 1","setmodel models/x/x.vmdl","thirdperson"]` devolve o que o console imprimiu. A pessoa pode fazer o mesmo com o menu do Ludora (INS).
- Salve seu trabalho: `workshop_upload app=<id> content_dir=<pasta> title=...` guarda o mod na Workshop como item privado (nunca público; quem publica é a pessoa). Atualize depois com o `item_id` de `workshop_my_uploads`.
- Jogos que só iniciam a partir da pasta real pelo Steam (Proton no Linux, launchers externos como o da Rockstar) não rodam a partir de uma instância de hardlinks: use uma instância **overlay**. `test_instance_create app=<id> name=mods kind=overlay swap_prefix=["drive_c/users/steamuser/Documents/<saves do jogo>"]` guarda só os arquivos do mod (no seu `files/`, escritos com `files_write root=instance`); `test_instance_launch` os coloca na instalação, inicia o jogo pelo Steam e um vigia os retira quando ele fecha, então o botão Jogar do Steam continua vanilla. `test_instance_restore` conclui uma sessão interrompida (travamento, reinício).
- Dá para indicar um jogo pelo id ou pelo nome. Se o nome for ambíguo, o erro lista os candidatos.
- As ferramentas de arquivos ficam presas a uma pasta raiz: `install`, `workshop`, `userdata` (só a pasta desse jogo), `sourcemods`, `steam` (somente leitura; os arquivos de login, perfil, amigos e cookies ficam escondidos), `data`.
- Não dá para desinstalar jogos pelo Ludora.
- `client_action validate` restaura os arquivos do jogo e apaga os mods manuais da pasta de instalação.
- `set_launch_options` só funciona com o cliente fechado. Fora isso, passe os argumentos em `args` no `launch_game`.
- Nunca altere jogos com VAC ou anti-cheat para jogar online. Teste offline (`-insecure`, servidores locais).
- O Ludora nunca pede credenciais. Se ninguém estiver conectado, peça para a pessoa entrar na janela do cliente.

Lista completa de ferramentas com os esquemas JSON: `ludora tools` (ou `tools/list` pelo MCP, ou `GET /tools` pelo HTTP).
