# Connect steamai to your AI tools.
#   .\connect-ai.ps1            -> prints the config for every client (changes nothing)
#   .\connect-ai.ps1 -Claude    -> also registers it in Claude Code (user scope) via `claude mcp add`
param([switch]$Claude)
$exe = (Resolve-Path (Join-Path $PSScriptRoot '..\..\target\steamai.exe') -ErrorAction SilentlyContinue)
if (-not $exe) { Write-Host 'target\steamai.exe not found: run scripts\build.ps1 first'; exit 1 }
$exe = $exe.Path
$json = $exe.Replace('\', '\\')

Write-Host "`n=== Claude Code ===" -ForegroundColor Cyan
Write-Host "claude mcp add --scope user steamai -- `"$exe`" mcp"
Write-Host "`n=== Claude Desktop / Cursor / Windsurf / LM Studio / Antigravity (mcp.json style) ===" -ForegroundColor Cyan
Write-Host @"
{
  "mcpServers": {
    "steamai": { "command": "$json", "args": ["mcp"] }
  }
}
"@
Write-Host "`n=== OpenAI Codex CLI (~/.codex/config.toml) ===" -ForegroundColor Cyan
Write-Host @"
[mcp_servers.steamai]
command = '$exe'
args = ["mcp"]
"@
Write-Host "`n=== Gemini CLI (~/.gemini/settings.json) ===" -ForegroundColor Cyan
Write-Host @"
{ "mcpServers": { "steamai": { "command": "$json", "args": ["mcp"] } } }
"@
Write-Host "`n=== Local models without MCP (Qwen via Ollama, scripts, curl) ===" -ForegroundColor Cyan
Write-Host "Start:  `"$exe`" serve --port 8787"
Write-Host "Tools:  GET  http://127.0.0.1:8787/tools   (JSON schemas, ready for function calling)"
Write-Host "Call:   POST http://127.0.0.1:8787/call/game_info  body {`"app`":`"terraria`"}"
Write-Host "Or plain CLI: `"$exe`" info terraria"

if ($Claude) {
    if (Get-Command claude -ErrorAction SilentlyContinue) {
        claude mcp add --scope user steamai -- "$exe" mcp
    } else { Write-Host "`n'claude' CLI not found in PATH" -ForegroundColor Yellow }
}
