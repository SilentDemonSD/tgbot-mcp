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

### Browser window

The browser is visible, so you can watch what the agent sees. It closes after an hour without use. A hidden one closes after 10 minutes. To hide it:

```toml
[browser]
visible = false
```

Restart the MCP server after changing this. `login-web` always shows a window.

You can cover the window, move it or close it. If you close or minimize it, the next picture opens it again. Opening the window can take keyboard focus. Later pictures do not.

On Windows, each picture is about 40 ms faster if `command` points straight at the program instead of `agent-browser.cmd`. With npm it is usually `C:/Users/you/AppData/Roaming/npm/node_modules/agent-browser/bin/agent-browser-win32-x64.exe`.

#### Least memory

A hidden browser can use about 145 MB instead of about 210 MB with Google's `chrome-headless-shell`. Download `chrome` and `chrome-headless-shell` **of the same version** from [Chrome for Testing](https://googlechromelabs.github.io/chrome-for-testing/), unpack both, and set:

```toml
[browser]
visible = false
chrome = "D:/browsers/chrome-win64/chrome.exe"
headless_shell = "D:/browsers/chrome-headless-shell-win64/chrome-headless-shell.exe"
```

`login-web` then uses that `chrome`. Update both together. If you change these settings after logging in, you may need to run `login-web` again. These copies do not update themselves, so replace them now and then for security fixes.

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
