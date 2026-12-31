# Connect your agent

`tgbot-mcp` is a standard MCP server that runs on your computer and talks over stdio. Any agent that can start a local MCP server can use it, listed here or not.

Finish [Setup](SETUP.md) first. If an agent says it can't find `tgbot-mcp`, give the full path instead, such as `C:/Users/you/.cargo/bin/tgbot-mcp.exe` or `/home/you/.cargo/bin/tgbot-mcp`. Apps opened from the desktop often don't see your terminal's `PATH`.

## With one command

| Agent | Command |
|:--|:--|
| Claude Code | `claude mcp add -s user tgbot -- tgbot-mcp serve` |
| Codex | `codex mcp add tgbot -- tgbot-mcp serve` |
| Gemini CLI | `gemini mcp add -s user tgbot tgbot-mcp serve` |
| GitHub Copilot CLI | `copilot mcp add tgbot -- tgbot-mcp serve` |
| OpenCode | `opencode mcp add tgbot --global -- tgbot-mcp serve` |
| Cline CLI | `cline mcp add tgbot -- tgbot-mcp serve` |
| Mistral Vibe | `vibe mcp add tgbot --transport stdio --command tgbot-mcp --arg serve` |
| Antigravity | `agy mcp add tgbot -- tgbot-mcp serve` |
| Qwen Code | `qwen mcp add tgbot tgbot-mcp serve` |
| Factory Droid | `droid mcp add tgbot tgbot-mcp serve --type stdio` |
| Auggie | `auggie mcp add tgbot --command tgbot-mcp --args "serve"` |
| Devin, formerly Windsurf | `devin mcp add -s user tgbot -- tgbot-mcp serve` |

## With a config file

Most agents read this JSON. If the file already has `mcpServers`, add only the `tgbot` entry.

```json
{
  "mcpServers": {
    "tgbot": { "command": "tgbot-mcp", "args": ["serve"] }
  }
}
```

| Agent | File |
|:--|:--|
| Cursor | `~/.cursor/mcp.json` |
| Claude Desktop | `%APPDATA%\Claude\claude_desktop_config.json` on Windows, `~/Library/Application Support/Claude/claude_desktop_config.json` on macOS |
| VS Code with Copilot, older Copilot CLI | `~/.copilot/mcp-config.json`. Also add `"type": "stdio"` and `"tools": ["*"]` to the entry |
| Kiro | `~/.kiro/settings/mcp.json` |
| Junie | `~/.junie/mcp/mcp.json` |
| JetBrains AI Assistant | Settings > Tools > AI Assistant > Model Context Protocol > Add |
| Warp | `~/.warp/.mcp.json` |
| Roo Code | MCP settings > Edit Global MCP |
| Cline in an editor | MCP Servers > Configure |

These use another format:

**Zed**, in `settings.json`:

```json
{ "context_servers": { "tgbot": { "command": "tgbot-mcp", "args": ["serve"] } } }
```

**Amp**, in `~/.config/amp/settings.json`:

```json
{ "amp.mcpServers": { "tgbot": { "command": "tgbot-mcp", "args": ["serve"] } } }
```

**Kilo Code**, in `~/.config/kilo/kilo.jsonc`:

```json
{ "mcp": { "tgbot": { "type": "local", "command": ["tgbot-mcp", "serve"], "enabled": true, "timeout": 120000 } } }
```

**Goose**, in `~/.config/goose/config.yaml`:

```yaml
extensions:
  tgbot:
    name: tgbot
    type: stdio
    cmd: tgbot-mcp
    args: [serve]
    enabled: true
    timeout: 300
```

**Continue**, in `.continue/mcpServers/tgbot.yaml` in your project:

```yaml
name: tgbot
version: 0.0.1
schema: v1
mcpServers:
  - name: tgbot
    type: stdio
    command: tgbot-mcp
    args: [serve]
```

**Crush**, in `~/.config/crush/crushrc`:

```bash
mcp add tgbot --command tgbot-mcp --args serve
```

## Give it enough time

The first call connects to Telegram and opens the browser, so it can take longer than an agent allows. Raise the limit in these agents:

| Agent | Default | Add to the `tgbot` entry |
|:--|:--|:--|
| Kilo Code | 30 s | `"timeout": 120000` |
| Codex, Mistral Vibe | 60 s | `tool_timeout_sec = 120` |
| Junie | 60 s | `"timeout": 120000` |
| Roo Code | 60 s | `"timeout": 120` |

## Several agents at once

You can connect every agent you use. They share one Telegram login, so one works at a time. The login is freed 2 minutes after an agent's last call, or when that agent closes. Until then, another agent gets a message telling it to wait and retry.

## What won't work

- **Agents that only run in the cloud**, such as ChatGPT or Claude in a web browser. They can't start a program on your computer, and `tgbot-mcp` opens no network port on purpose.
- **Models that can't read images** still get the exact text, formatting and buttons, but not the picture.
