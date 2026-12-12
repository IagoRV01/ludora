# Test your mods in Counter-Strike 2 with the Ludora menu.
# 1. Starts the Ludora menu (press INS anywhere, also inside the game, to show/hide it).
# 2. In the menu choose "Abrir CS2 en modo pruebas" (or click a mod): CS2 opens with the
#    Workshop Tools, -insecure (no VAC servers) and the mod's addon on de_dust2.
# 3. When the map has loaded, pick the mod and the camera options in the menu.
$menu = Join-Path $PSScriptRoot '..\..\target\ludora-menu.exe'
Start-Process $menu
