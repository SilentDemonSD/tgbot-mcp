# Setup

## You need

- A **spare** Telegram account. Automation can get an account restricted.
- `api_id` and `api_hash` from <https://my.telegram.org>.
- [`agent-browser`](https://github.com/vercel-labs/agent-browser) and Chrome.
- Your bot, already running.

## 1. Configure

Copy `tgbot-mcp.example.toml` to `.tgbot-mcp/tgbot-mcp.toml` in your home folder and fill it in. To keep it elsewhere, add `--config <path>` to every command.

The current folder is never searched, so a project an agent opens can't supply its own config.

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

Restart the MCP server after changing this. `login` always shows a window.

You can cover the window, move it or close it. If you close or minimize it, the next picture opens it again. Opening the window can take keyboard focus. Later pictures do not.

#### Least memory

A hidden browser can use about 145 MB instead of about 210 MB with Google's `chrome-headless-shell`. Download `chrome` and `chrome-headless-shell` **of the same version** from [Chrome for Testing](https://googlechromelabs.github.io/chrome-for-testing/), unpack both, and set:

```toml
[browser]
visible = false
chrome = "D:/browsers/chrome-win64/chrome.exe"
headless_shell = "D:/browsers/chrome-headless-shell-win64/chrome-headless-shell.exe"
```

`login` then uses that `chrome`. Update both together. If you change these settings after logging in, you may need to run `login` again. These copies do not update themselves, so replace them now and then for security fixes.

## 2. Log in

```
tgbot-mcp login
```

`login` does everything once:

1. It asks for the phone number, code and password in the terminal. If the account is already logged in, it skips this.
2. It opens Telegram Web, reads the login code shown there and approves it with the same account.
3. If the account has a two-step password, Telegram Web may ask for it too. Type it in the window.
4. The window closes once the login is detected.

If the code can't be read, scan it with your phone or log in by hand in the same window. You have 5 minutes.

Both logins stay in `data_dir` and are reused every time. Telegram lists them under Settings > Devices, where you can end them. If you log in with a different account, the old Telegram Web login is removed from this computer first. Stop the MCP server before running `login` again, because only one program can use the login at a time.

## 3. Check

```
tgbot-mcp probe
```

This opens every configured chat, saves its structure and picture in `data_dir/probe`, and prints how long each one took. It sends nothing.

## 4. Connect an agent

```
claude mcp add tgbot -- tgbot-mcp serve
```

## Protect the login

`tgbot-mcp` never gives the login to the agent. An agent with its own shell or file tools could still open `data_dir`, or control the browser session directly. Block both. For Claude Code, add this to `~/.claude/settings.json` with your own `data_dir`:

```json
{
  "permissions": {
    "deny": [
      "Read(~/.tgbot-mcp/**)",
      "Edit(~/.tgbot-mcp/**)",
      "Bash(*tgbot-mcp*)",
      "PowerShell(*tgbot-mcp*)",
      "Bash(agent-browser *--session*)",
      "PowerShell(agent-browser *--session*)"
    ]
  }
}
```

These rules stop ordinary access, not every trick a shell allows. For full separation, use a spare account that is only in your test chats, or run the server as another OS user.
