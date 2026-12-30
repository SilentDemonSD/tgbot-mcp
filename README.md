<div align="center">

<img src="docs/assets/banner.svg" alt="tgbot-mcp: See your bot the way users do." width="100%">

### Give your coding agent eyes on Telegram

[![Status](https://img.shields.io/badge/Status-Early_preview-1E9BFF?style=for-the-badge&labelColor=0D1117)](#status) [![Rust](https://img.shields.io/badge/Built_with-Rust-F4511E?style=for-the-badge&logo=rust&logoColor=white&labelColor=0D1117)](https://www.rust-lang.org) [![MCP](https://img.shields.io/badge/Works_with-MCP_clients-1E9BFF?style=for-the-badge&labelColor=0D1117)](https://modelcontextprotocol.io)

Made for MCP agents such as

[![Claude Code](https://img.shields.io/badge/Claude_Code-0D1117?style=flat-square&logo=claude)](https://claude.com/claude-code) [![Codex](https://img.shields.io/badge/Codex-0D1117?style=flat-square)](https://github.com/openai/codex) [![Cursor](https://img.shields.io/badge/Cursor-0D1117?style=flat-square&logo=cursor&logoColor=white)](https://cursor.com)

[Why](#why) · [Tools](#tools) · [Quick start](#quick-start) · [Safety](#safety) · [Status](#status) · [Docs](#documentation)

</div>

`tgbot-mcp` lets a coding agent use your Telegram bot as a real user. After every action the agent gets a **screenshot** from Telegram Web and the **exact structure** behind it: formatting, buttons, colours and callback data.

## Why

An agent can write a bot, but it can't see the result. The Bot API shows what was sent, not what a person sees. So you end up describing broken layouts by hand.

```
agent edits the bot  →  tgbot-mcp uses it as a real user
        ↑                              ↓
   agent fixes it    ←   screenshot + exact structure
```

The screenshot shows that a button label is cut off. The structure shows which button, and what to change.

## Tools

| Tool | What it does |
|:--|:--|
| `tg_look` | Shows a chat or one message. Changes nothing |
| `tg_send` | Sends text, a command or a file, waits, and shows the result |
| `tg_press` | Presses a button, then shows the popup, edits and new messages |

Designed for private chats, groups, channels and forum topics. Every input and output is in [docs/TOOLS.md](docs/TOOLS.md).

## Quick start

You need Rust 1.88 or newer, Chrome, [`agent-browser`](https://github.com/vercel-labs/agent-browser), a **spare** Telegram account, and an `api_id` and `api_hash` from [my.telegram.org](https://my.telegram.org).

**1. Install**

```bash
cargo install --locked --git https://github.com/SilentDemonSD/tgbot-mcp
```

**2. Configure.** Save [`tgbot-mcp.example.toml`](tgbot-mcp.example.toml) as `tgbot-mcp.toml` and list the chats the agent may use:

```toml
[chats]
private = "@my_bot"
group = -1001111111111
forum = { id = -1003333333333, topics = [12, 15] }
```

**3. Log in and check**

```bash
tgbot-mcp login
tgbot-mcp login-web
tgbot-mcp probe
```

Telegram Web runs in a browser window you can watch. To hide it, set `visible = false` under `[browser]`.

`probe` opens each chat, saves a picture and its structure, and prints the time taken. It sends nothing.

**4. Connect your agent.** For Claude Code:

```bash
claude mcp add tgbot -- tgbot-mcp serve --config /full/path/tgbot-mcp.toml
```

Then ask: *"Send /start to my bot, open every menu, and fix anything that looks wrong."*

Chat setup and permissions are in [docs/SETUP.md](docs/SETUP.md).

## Safety

- **Only the chats you list.** The agent picks an alias and can't pass a chat ID.
- **Only the folders you list.** Files elsewhere can't be uploaded.
- **No bot token needed.** The bot runs as usual.
- **Your login stays on your computer,** in `data_dir`. Anyone who has that folder has the account.
- **Use a spare account.** Telegram can restrict accounts that are automated.

## Status

Early preview. What has and hasn't been checked:

| | |
|:--|:--|
| MCP over stdio, chat allowlist, topic filtering, button and rich message mapping | Covered by automated tests |
| Telegram Web in a visible or hidden browser, including spotting a missing login | Tested on Windows against the real site |
| Screenshots and button presses in real, logged-in chats | **Not tested yet** |
| Mini Apps, channel comments, several accounts | Not built yet |

Telegram Web can differ slightly from the phone apps.

## Built for RMLX

`tgbot-mcp` is made first for [RMLX](https://github.com/SilentDemonSD/RMLX), a mirror and leech bot in Rust, so agents working on it can check its menus, settings and progress messages as users see them. It works with any Telegram bot, in any language.

## Development

```bash
cargo test
cargo test -- --include-ignored
cargo clippy --all-targets -- -D warnings
```

The second command also opens Telegram Web in a visible and then a hidden browser. No account is needed.

## Documentation

- [Setup](docs/SETUP.md)
- [Tools](docs/TOOLS.md)
- [Architecture](docs/ARCHITECTURE.md)

Built with [vaegram](https://github.com/rjriajul/vaegram), [rmcp](https://github.com/modelcontextprotocol/rust-sdk) and [agent-browser](https://github.com/vercel-labs/agent-browser). Not affiliated with Telegram.

Licensed under [Apache-2.0](LICENSE).
