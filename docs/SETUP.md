# Setup

## You need

- A **spare** Telegram account. Automation can get an account restricted.
- `api_id` and `api_hash` from <https://my.telegram.org>.
- [`agent-browser`](https://github.com/vercel-labs/agent-browser) and Chrome.
- Your bot, already running.

## 1. Configure

Copy `tgbot-mcp.example.toml` to `tgbot-mcp.toml` and fill it in. Git ignores that file.

Chats, set up with the spare account:

| Type | What to do |
|---|---|
| Private | Open the bot and press Start |
| Group | Add the bot. By default it sees only commands, replies and similar messages |
| Channel | Make the bot an admin so it can post |
| Forum | Turn on topics in a group, then add the bot |

## 2. Log in

```
tgbot-mcp login
tgbot-mcp login-web
```

`login` asks for the phone number, code and password in the terminal. `login-web` opens a visible Telegram Web window. Log in to the **same account** there. The window closes once the login is detected.

## 3. Check

```
tgbot-mcp probe
```

This opens every configured chat, saves its structure and picture in `data_dir/probe`, and prints how long each one took. It sends nothing.

## 4. Connect an agent

```
claude mcp add tgbot -- tgbot-mcp serve --config E:/Projects/TGUI-MCP/tgbot-mcp.toml
```
