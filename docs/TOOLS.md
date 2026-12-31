# Tools

There are three tools. Each one returns the resulting UI, so the agent never acts without seeing the outcome.

`chat` is always an alias from `tgbot-mcp.toml`, such as `private` or `forum`. `topic` is a topic ID and applies only to forum chats.

## `tg_look`

Shows a chat or one message. Changes nothing.

| Input | Required | Meaning |
|---|---|---|
| `chat` | yes | Chat alias |
| `topic` | no | Topic ID |
| `message_id` | no | Show this message only |
| `limit` | no | Number of recent messages, 1 to 50, default 5 |
| `picture` | no | `message` (default): the newest message, or the one in `message_id`. `chat`: the whole chat. `none` |

## `tg_send`

Sends text, a command or a file, then waits for the bot.

| Input | Required | Meaning |
|---|---|---|
| `chat` | yes | Chat alias |
| `topic` | no | Topic ID |
| `text` | one of these | Text, command or file caption. Sent literally |
| `file` | one of these | Path inside one of the `upload_dirs` |
| `reply_to` | no | Message ID to reply to |
| `picture` | no | `message` (default): cropped from the sent command down to the last reply. `chat` or `none` |

## `tg_press`

Presses a button, then waits for the bot.

| Input | Required | Meaning |
|---|---|---|
| `chat` | yes | Chat alias |
| `topic` | no | Topic ID |
| `message_id` | yes | Message that has the button |
| `button` | one of these | Exact button text |
| `row`, `column` | one of these | Position, counted from 0. Use when two buttons share a text |
| `picture` | no | As above |

## Result

```json
{
  "chat": "private",
  "press": { "kind": "answer", "text": "Saved", "alert": false },
  "changes": [{ "kind": "edited", "message_id": 482 }],
  "timed_out": false,
  "messages": [
    {
      "id": 482,
      "from": "Shop Bot",
      "outgoing": false,
      "edited": true,
      "html": "<b>Choose a plan</b>",
      "keyboard": {
        "kind": "inline",
        "rows": [[{ "text": "Pro", "style": "primary", "action": "callback", "value": "plan:pro" }]]
      }
    }
  ]
}
```

Empty fields are left out. An image block follows the JSON. If the picture fails, `picture_error` says why and the structure is still returned.

`timed_out: true` with no `changes` means the bot did not react. That is a finding, not a tool failure.

## Errors

Every error says what to do next.

| Case | Hint |
|---|---|
| Unknown alias | Lists the configured aliases |
| Topic not allowed | Lists the allowed topics |
| No such button | Lists the buttons on that message |
| Not logged in | Names the command to run |
| Flood wait, or too many actions | Nothing is sent. Gives the seconds to wait |
