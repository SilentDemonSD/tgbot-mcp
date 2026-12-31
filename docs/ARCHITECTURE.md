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
| `main` | Commands: `serve`, `login`, `probe` | Telegram or browser details |
| `config` | Reading and checking `tgbot-mcp.toml` | Everything else |
| `error` | One error type; each error tells the agent what to do next | Everything else |
| `chats` | The allowlist: turning an alias into a chat ID and topic | MCP, browser |
| `screen` | Serializable types: `Screen`, `MessageView`, `ButtonView`, `Change` | MCP, browser, network |
| `pacer` | Spacing out actions and pausing after a flood wait | MCP, browser |
| `telegram` | The `vaegram` client, the update watcher, mapping messages to `screen` types | MCP, browser |
| `browser` | The `agent-browser` process, Telegram Web links, message selectors | MCP, `vaegram` |
| `tester` | Combining the parts into look, send and press | MCP |
| `server` | MCP tool definitions and result encoding | `vaegram`, `agent-browser` |

### Rules

1. Dependencies point down only. `telegram` and `browser` never import each other.
2. `vaegram` types stop at `telegram`. The rest of the code uses `screen` types.
3. `agent-browser` commands stop at `browser`. Replacing it with direct Chrome control changes that module only.
4. Every chat passes through `chats`. No tool accepts a raw chat ID.
5. Every message passes through `Telegram::belongs`, which compares its chat and topic with the allowed ones.
6. Stdout belongs to MCP. Diagnostics go to stderr.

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
| One browser stays open | Loading Telegram Web took about 2.5 s on the development PC |
| Chats change by link, without a reload | Avoids that load |
| Open, wait and capture run as one `agent-browser batch` | Each separate command cost about 0.7 s |
| Telegram work never goes through the browser | MTProto is faster and exact |
| The chat opens in the browser while the bot is still answering | The page is ready when the reply is. On the development PC a picture added about 0.1 s to a `/help` test |
| The picture waits until the page is still for 500 ms, counted from when it last changed | No half-loaded picture, and usually no extra wait |
| Only the command and its reply are captured, at phone width | Smaller images and fewer tokens |
| A message taller than the page makes the page taller for one picture | The message is never cut off, up to 3,800 px |

One lock guards the browser because it has one page. Actions in the same chat and topic take turns, picture included. Other Telegram calls do not wait.

## Rate limits

`pacer` and `vaegram` keep the account at a person's pace. A wait of up to 5 seconds happens silently. A longer one is refused at once with the seconds to wait, so an agent never hangs.

| Limit | Set by |
|---|---|
| 3 sends or presses in 3 seconds | `pacer` |
| 600 sends and presses an hour | `pacer` |
| 20 messages a minute in one group | `pacer` and `vaegram` |
| 1 message a second in one chat | `vaegram` |
| After a flood wait, no sends or presses until it is over | `pacer` |
| After `PEER_FLOOD`, Telegram's spam limit, none for an hour | `pacer` |

`tg_look` stays available during these pauses. The counts start again when the login is freed after 2 idle minutes or the server restarts.

## Browser window

The window is visible unless `visible = false` is set under `[browser]`. `login` always shows it. The picture size is the same either way.

| Event | What happens |
|---|---|
| `visible` changed while the browser is running | `agent-browser` restarts the browser in the new mode |
| Window closed between captures | The next capture opens it again |
| Window minimized | Chrome cannot capture it, so setting the page size fails. The browser is restarted once and the capture is repeated |
| The repeat fails too | The error is returned. There is no further retry |

The page size and colours are sent with every capture. That costs about 13 ms, restores them after a restart, and catches a minimized window at once instead of after a 30 s wait.

On Windows, opening the window sometimes takes keyboard focus. Captures in an open window do not. `agent-browser tab` can restore a minimized window but took focus when tested, so it is not used.

The browser closes 2 minutes after the last call. The next capture starts it again.

## Browser memory

Memory used by all browser processes on the Telegram Web login page, measured on Windows 11 in December 2026:

| Browser | Memory | Used |
|---|---|---|
| Chrome, normal settings | About 370 MB | No |
| Chrome, lean settings | About 212 MB | **Yes** |
| Moli 1.1.38 | About 100 MB | Optional. It has no window |
| `chrome-headless-shell` | About 145 MB | Optional. It has no window |
| Firefox through `agent-browser` | Not measured | No. It can't keep a saved login |
| Lightpanda | Not measured | No. It can't draw a real page |
| Opera 142 | Not measured | Optional |
| Servo 0.9.0 | Not useful | No. Telegram Web says it is not supported |
| Obscura | Not useful | No. Telegram Web stays blank |

The lean settings turn off graphics acceleration, extensions and background services. On a test page, 0.004% of the pixels changed visibly and the capture time stayed the same.

`chrome-headless-shell` 159 was compared with Chrome on the live Telegram Web page. Text, code, emoji and other scripts looked the same, with lines up to about 2 pixels higher or lower.

## Choice of browser

`browser.program` can be any Chromium browser, `chrome-headless-shell` or Moli. `BrowserConfig::engine` recognizes the type by file name. Each program name has its own profile, because a profile opened by an older version can lose data. When another account logs in, the logins of the old account are removed from every profile.

In some browsers, such as Opera and Moli, `agent-browser` loses the reply when it sets the page size, although the size is applied. When that happens, the size is sent alone from then on, and the next step checks that it was applied.

### Moli

Moli is a browser written in Rust. On the live Telegram Web page, a test message with Telegram's own styles had the same position and size as in `chrome-headless-shell`. Button text sat about 1 pixel higher and Japanese text looked thinner.

`agent-browser` can't start Moli, so `browser::moli` does. It picks a free port, stops Moli after 10 minutes without use, and replaces a process left over from a crash. Two of its habits need care:

- About one page load in 45 stalled. A load may take 12 seconds and is tried once more.
- It saves `localStorage`, where Telegram Web keeps its login, only every few seconds. It is never stopped within 5 seconds of its last use.

Moli has no list of allowed sites. Everything except `web.telegram.org` and its subdomains is sent to a proxy address where nothing listens, so it fails.

## Login

`login` logs in over MTProto, then opens Telegram Web. Telegram Web shows a QR code holding a one-time token. `browser` reads the code from the page, and `telegram` approves the token with `auth.acceptLoginToken`, which is what the phone app does after a scan. `main` connects the two, so they still don't import each other. The token stays in memory. After one approval no further code is accepted.

## Security

| Threat | Protection |
|---|---|
| Hostile text in a message tells the agent to open another chat | Tools take aliases only. IDs and usernames are not inputs |
| Guessed message IDs. In private chats they are numbered per account, not per chat | `vaegram` drops messages from other chats, and `belongs` checks again |
| A reply that lands in another topic | `reply_to` is looked up and checked before sending |
| Reading login codes to take over the account | Chat `777000` is refused after the name is resolved |
| Uploading the session or `api_hash` | `data_dir` and the config file are refused before `upload_dirs` is checked, after links are resolved |
| A link or page sends data elsewhere | The browser reaches only `web.telegram.org` and its subdomains. Raw IP addresses fail too |
| A hostile repository supplies a config or browser options | The config is read from the home folder or `--config`, never the current folder. `agent-browser` runs in `data_dir`, and `AGENT_BROWSER_*` variables are removed |
| A network path in `file` makes Windows send its login to another computer | Network and device paths are refused before they are opened |
| `agent-browser` opens a local port that shows and controls the page | It is closed before Telegram Web opens. If that fails, nothing is opened |
| A link in sent text shows a preview of another chat's post | Link previews are off for sent text |
| Buttons that share a phone number, location or contacts | Never pressed. Links and web apps are returned as text, not opened |
| Other users on the computer | On Linux and macOS a new `data_dir` is readable only by its owner |

The session file and browser profile in `data_dir` each give **full access to the account**. Telegram has no login limited to certain chats, so the limits are enforced here. A program running as the same OS user can bypass them. The browser's own debugging port, which `agent-browser` needs, also stays open to local programs while the browser runs. On a computer shared with people you don't trust, don't run this.

A file is checked just before it is uploaded, but a program that can write to an `upload_dirs` folder could still swap it at that moment. List only folders you trust. [Setup](SETUP.md#protect-the-login) shows how to block an agent from doing so.

Message text comes from other people. The server labels it as untrusted so agents treat it as data.

## Known limits

- Telegram Web is not the phone app. Small visual differences are possible.
- One server at a time per account, because a session file allows one client. It lets go of the login and the browser 2 minutes after its last call, so another agent can take over.
- Reply keyboards sit below the chat, so they appear only in a whole-chat picture.
- Telegram Web can change its page and break the selectors. They are all in `src/browser`.

## Not included yet

Mini Apps, channel comment threads, several accounts, HTTP transport, saved test scenarios and Android screenshots.
