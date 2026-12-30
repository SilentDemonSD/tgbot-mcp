# tgbot-mcp architecture

## Purpose

A coding agent that builds or ports a Telegram bot cannot see what the bot looks like. `tgbot-mcp` gives it a real user account that talks to the bot and returns two views of every result:

- **Structure**: exact text, formatting, buttons, colours and callback data, read over MTProto.
- **Picture**: a screenshot of the same message in the real Telegram Web client.

The picture shows that something looks wrong. The structure shows what to change in the code.

## Overview

```
coding agent
    │  MCP over stdio
server            tool names, inputs, results
    │
tester            look, send, press
    ├── chats     alias → allowed chat and topic
    ├── telegram  vaegram: read, send, press, watch for changes
    ├── browser   agent-browser: open message, take picture
    └── screen    plain data describing what is on screen
```

## Modules

| Module | Owns | Must not know about |
|---|---|---|
| `main` | Commands: `serve`, `login`, `login-web`, `probe` | Telegram or browser details |
| `config` | Reading and checking `tgbot-mcp.toml` | Everything else |
| `error` | One error type; each error tells the agent what to do next | Everything else |
| `chats` | The allowlist: turning an alias into a chat ID and topic | MCP, browser |
| `screen` | Serializable types: `Screen`, `MessageView`, `ButtonView`, `Change` | MCP, browser, network |
| `telegram` | The `vaegram` client, the update watcher, mapping messages to `screen` types | MCP, browser |
| `browser` | The `agent-browser` process, Telegram Web links, message selectors | MCP, `vaegram` |
| `tester` | Combining the parts into look, send and press | MCP |
| `server` | MCP tool definitions and result encoding | `vaegram`, `agent-browser` |

### Rules

1. Dependencies point down only. `telegram` and `browser` never import each other.
2. `vaegram` types stop at `telegram`. The rest of the code uses `screen` types.
3. `agent-browser` commands stop at `browser`. Replacing it with direct Chrome control changes that module only.
4. Every chat passes through `chats`. No tool accepts a raw chat ID.
5. Stdout belongs to MCP. Diagnostics go to stderr.

## Flow of one press

1. `chats` resolves `forum` and topic `12`, or rejects the call.
2. `telegram` starts watching that chat **before** pressing, so a fast reply is not missed.
3. `telegram` presses the button and records the popup, link or copied text.
4. The watcher collects new, edited and deleted messages until the chat is quiet or time runs out.
5. `browser` opens the affected message and captures it.
6. `server` returns the changes, the current message and the image.

## Chat types

| Type | Telegram Web route | Message ID in the page |
|---|---|---|
| Private | `#<user id>` | Same as Telegram's |
| Basic group | `#-<group id>` | Same as Telegram's |
| Supergroup, channel | `#-<id without the -100 prefix>` | Telegram's ID plus a fixed offset |
| Topic | The supergroup route plus `thread=<topic id>` | Telegram's ID plus the offset |

`message=<id>` opens the chat at one message.

## Speed

| Decision | Reason |
|---|---|
| One hidden browser stays open | Loading Telegram Web took about 2.5 s on the development PC |
| Chats change by link, without a reload | Avoids that load |
| Open, wait and capture run as one `agent-browser batch` | Each separate command cost about 0.7 s |
| Telegram work never goes through the browser | MTProto is faster and exact |
| Waiting is for a specific message, never a fixed delay | Faster and more reliable |
| Only the message is captured, at phone width | Smaller images and fewer tokens |

One lock guards the browser because it has one page. Telegram calls do not wait for it.

## Sessions and security

- The `vaegram` session file and the browser profile each give **full access to the account**. Both live in `data_dir`, outside the repository. Use a spare account.
- `agent-browser` runs in its own hidden session named `tgbot-mcp`, separate from the shared browser other agents use.
- `api_id` and `api_hash` live in `tgbot-mcp.toml`, which git ignores.
- The bot token is never needed.
- Message text comes from other people. The server labels it as untrusted so agents treat it as data.
- Files can be sent only from the folders listed in `upload_dirs`.

## Known limits

- Telegram Web is not the phone app. Small visual differences are possible.
- One server process per account, because a session file allows one client.
- Reply keyboards sit below the chat, so they appear only in a whole-chat picture.
- Telegram Web can change its page and break the selectors. They are kept in one file.

## Not included yet

Mini Apps, channel comment threads, several accounts, HTTP transport, saved test scenarios and Android screenshots.
