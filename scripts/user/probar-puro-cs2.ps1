# Test your mods in Counter-Strike 2 with the in-game Ludora menu.
# Opens CS2 from the Ludora test instance (the real install is never modified) in tools mode
# on de_dust2, and starts the Ludora menu next to it. Inside the game press INS:
# arrows move, Enter / right applies, INS closes.
$ludora = Join-Path $PSScriptRoot '..\..\target\ludora.exe'
$list = & $ludora test_instance_list 730 | ConvertFrom-Json
if ($list.count -eq 0) { & $ludora test_instance_create 730 name=mods | Out-Null; $name = 'mods' } else { $name = $list.instances[0].name }
& $ludora test_instance_launch 730 "name=$name" "args=-tools -insecure -condebug -addon puro +map de_dust2"
