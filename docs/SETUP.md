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

### Browser

You don't have to set anything. The installed Chrome is used in a visible window, so you can watch what the agent sees.

To use another browser, give its full path:

```toml
[browser]
program = "C:/Users/you/AppData/Local/Programs/Opera/opera.exe"
```

| Browser | Window | Memory on the login page |
|---|---|---|
| Chrome, Chromium, Edge, Brave, Opera and other Chromium browsers | Yes | About 210 to 300 MB |
| [`chrome-headless-shell`](https://googlechromelabs.github.io/chrome-for-testing/) | No | About 145 MB |
| [Moli](https://github.com/lexmount/moli) 1.1.38 or newer, written in Rust | No | About 100 MB |

Chrome, Chrome for Testing, Opera, `chrome-headless-shell` and Moli are tested. Edge and Brave should work the same way but are not tested. Firefox is refused because it can't keep the login.

- It never touches your own browser data. Each browser gets a separate profile in `data_dir`.
- After changing `program`, run `tgbot-mcp login` once. If the account is already logged in, you type nothing. Changing back needs no new login.
- An account with a two-step password needs a browser with a window for `login`, so you can type it.
- To hide the window, set `visible = false`. `login` still shows it.
- Restart the MCP server after a change.
- The type is recognized by the file name, so don't rename `moli` or `chrome-headless-shell`.
- Browsers you unpack yourself don't always update themselves. Replace them now and then for security fixes.

You can cover the window, move it or close it. If you close or minimize it, the next picture opens it again. Opening the window can take keyboard focus. Later pictures do not. A visible browser closes after an hour without use, a hidden one after 10 minutes.

Moli is young and has not been tested with a logged-in account yet. If a picture looks wrong, use another browser.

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
claude mcp add -s user tgbot -- tgbot-mcp serve
```

For every other agent, see [Connect your agent](AGENTS.md).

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
