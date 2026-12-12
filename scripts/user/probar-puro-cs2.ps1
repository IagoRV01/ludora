# Try the Puro (Changed) agent in Counter-Strike 2, locally and offline.
# Opens CS2 with the Workshop Tools and the "puro" addon on de_dust2 (-insecure: no VAC servers).
# In the CS2 console (~) type:   exec ludora_puro
#   -> sv_cheats 1, setmodel models/puro/puro.vmdl, third-person camera. Type "firstperson" to go back.
# If "setmodel" is refused, open the Asset Browser, filter "puro" and preview models/puro/puro.vmdl there.
$exe = Join-Path $PSScriptRoot '..\..\target\ludora.exe'
& $exe launch_game 730 mode=direct "args=-tools -addon puro -insecure +map de_dust2"
