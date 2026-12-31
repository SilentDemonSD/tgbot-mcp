<div align="center">

<img src="docs/assets/banner.svg" alt="tgbot-mcp: See your bot the way users do." width="100%">

### Give your coding agent eyes on Telegram

[![Status](https://img.shields.io/badge/Status-Early_preview-1E9BFF?style=for-the-badge&labelColor=0D1117)](#status) [![Rust](https://img.shields.io/badge/Built_with-Rust-F4511E?style=for-the-badge&logo=rust&logoColor=white&labelColor=0D1117)](https://www.rust-lang.org) [![MCP](https://img.shields.io/badge/Works_with-MCP_clients-1E9BFF?style=for-the-badge&labelColor=0D1117)](https://modelcontextprotocol.io)

Works with every agent that can run a local MCP server

[![Claude Code](https://img.shields.io/badge/Claude_Code-0D1117?style=flat-square&logo=claude)](https://claude.com/claude-code) [![Codex](https://img.shields.io/badge/Codex-0D1117?style=flat-square)](https://github.com/openai/codex) [![Cursor](https://img.shields.io/badge/Cursor-0D1117?style=flat-square&logo=cursor&logoColor=white)](https://cursor.com) [![GitHub Copilot](https://img.shields.io/badge/GitHub_Copilot-0D1117?style=flat-square&logo=githubcopilot&logoColor=white)](https://github.com/features/copilot) [![Gemini CLI](https://img.shields.io/badge/Gemini_CLI-0D1117?style=flat-square&logo=googlegemini&logoColor=white)](https://github.com/google-gemini/gemini-cli) [![OpenCode](https://img.shields.io/badge/OpenCode-0D1117?style=flat-square)](https://opencode.ai) [![Zed](https://img.shields.io/badge/Zed-0D1117?style=flat-square&logo=zedindustries&logoColor=white)](https://zed.dev) [![JetBrains](https://img.shields.io/badge/JetBrains-0D1117?style=flat-square&logo=jetbrains&logoColor=white)](https://www.jetbrains.com/junie/) [![Cline](https://img.shields.io/badge/Cline-0D1117?style=flat-square&logo=cline&logoColor=white)](https://cline.bot) [![Kiro](https://img.shields.io/badge/Kiro-0D1117?style=flat-square)](https://kiro.dev) [![All agents](https://img.shields.io/badge/All_agents-1E9BFF?style=flat-square)](docs/AGENTS.md)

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

You need Chrome or [another browser](docs/SETUP.md#browser), [`agent-browser`](https://github.com/vercel-labs/agent-browser), a **spare** Telegram account, and an `api_id` and `api_hash` from [my.telegram.org](https://my.telegram.org).

**1. Install**

Download the ready-made program. You don't need Rust.

| System | Download |
|:--|:--|
| Windows | [x64](https://github.com/SilentDemonSD/tgbot-mcp/releases/latest/download/tgbot-mcp-x86_64-pc-windows-msvc.zip) |
| Linux | [x64](https://github.com/SilentDemonSD/tgbot-mcp/releases/latest/download/tgbot-mcp-x86_64-unknown-linux-musl.tar.gz) · [ARM64](https://github.com/SilentDemonSD/tgbot-mcp/releases/latest/download/tgbot-mcp-aarch64-unknown-linux-musl.tar.gz) |
| macOS | [Apple silicon](https://github.com/SilentDemonSD/tgbot-mcp/releases/latest/download/tgbot-mcp-aarch64-apple-darwin.tar.gz) · [Intel](https://github.com/SilentDemonSD/tgbot-mcp/releases/latest/download/tgbot-mcp-x86_64-apple-darwin.tar.gz) |

Unpack it into a folder on your `PATH`.

To build it yourself with Rust 1.88 or newer:

```bash
cargo install --locked --git https://github.com/SilentDemonSD/tgbot-mcp
```

**2. Configure.** Save [`tgbot-mcp.example.toml`](tgbot-mcp.example.toml) as `.tgbot-mcp/tgbot-mcp.toml` in your home folder and list the chats the agent may use:

```toml
[chats]
private = "@my_bot"
group = -1001111111111
forum = { id = -1003333333333, topics = [12, 15] }
```

**3. Log in once and check**

```bash
tgbot-mcp login
tgbot-mcp probe
```

`login` asks for your phone number and code in the terminal. It then opens Telegram Web and approves its login code with that same account, so there is no second login. Both logins are saved and reused until you end them in Telegram.

Telegram Web runs in a browser window you can watch. To hide it, set `visible = false` under `[browser]`.

`probe` opens each chat, saves a picture and its structure, and prints the time taken. It sends nothing.

**4. Connect your agent.** For Claude Code:

```bash
claude mcp add -s user tgbot -- tgbot-mcp serve
```

Codex, Cursor, VS Code, Gemini CLI and more than 20 others are in [Connect your agent](docs/AGENTS.md).

Then ask: *"Send /start to my bot, open every menu, and fix anything that looks wrong."*

Chat setup and permissions are in [docs/SETUP.md](docs/SETUP.md).

## Safety

The agent gets three tools and nothing else. Every limit below is enforced in code, not by asking the agent to behave.

| The agent can't | Why |
|:--|:--|
| Open a chat you didn't list | It picks an alias. There is no input for a chat ID or username |
| Read another chat or topic by guessing message IDs | Every message is checked against the allowed chat and topic before it is returned |
| Post into another topic by replying to a message there | The replied-to message must be in the allowed chat and topic |
| Read your Telegram login codes | Telegram's service chat is refused, even if you list it |
| Upload your login or config | `data_dir` and the config file are refused, even inside an allowed folder |
| Upload other files | Only files inside `upload_dirs`. The default is none |
| Send the browser to another site | The browser can only reach `web.telegram.org` |

The project folder an agent works in can't supply the config or change the browser's settings. Pictures are deleted from disk once read.

**What this can't stop.** An agent that can also run commands as you can read any file you can, including the saved login. Block that in your agent's own settings, and see [Protect the login](docs/SETUP.md#protect-the-login). Use a **spare account**: it keeps your own chats out of reach, and Telegram can restrict automated accounts.

## Status

Early preview. What has and hasn't been checked:

| | |
|:--|:--|
| MCP over stdio, chat allowlist, topic filtering, button and rich message mapping | Covered by automated tests |
| Refusing other chats, other topics, foreign replies and private files | Covered by automated tests |
| Telegram Web in a visible or hidden browser, reading its login code, blocking other sites | Tested on Windows against the real site |
| Approving the web login with a real account | Tested on Windows |
| Screenshots, commands, link and menu buttons, edits and deletions in a real bot chat | Tested on Windows |
| File uploads, topics and two-step password | **Not tested with a real account yet** |
| Using a real bot on Linux and macOS | **Not tested yet** |
| Mini Apps, channel comments, several accounts | Not built yet |

Telegram Web can differ slightly from the phone apps.

## Development

```bash
cargo test
cargo test -- --include-ignored
cargo clippy --all-targets -- -D warnings
```

The second command also opens Telegram Web in a visible and then a hidden browser, so keep `tgbot-mcp` idle while it runs. No account is needed.

## Documentation

- [Setup](docs/SETUP.md)
- [Connect your agent](docs/AGENTS.md)
- [Tools](docs/TOOLS.md)
- [Architecture](docs/ARCHITECTURE.md)

Built with [vaegram](https://github.com/rjriajul/vaegram), [rmcp](https://github.com/modelcontextprotocol/rust-sdk), [rqrr](https://github.com/WanzenBug/rqrr) and [agent-browser](https://github.com/vercel-labs/agent-browser). Not affiliated with Telegram.

Licensed under [Apache-2.0](LICENSE).
