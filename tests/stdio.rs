use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};

struct Session {
    process: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    folder: PathBuf,
}

impl Session {
    fn start(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("tgbot-mcp-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let config = folder.join("config.toml");
        let data_dir = folder.join("missing");
        std::fs::write(
            &config,
            format!("api_id = 1\napi_hash = \"x\"\ndata_dir = '{}'\n[chats]\nprivate = \"@bot\"\n", data_dir.display()),
        )
        .unwrap();
        let mut process = Command::new(env!("CARGO_BIN_EXE_tgbot-mcp"))
            .args(["serve", "--config"])
            .arg(&config)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = process.stdin.take().unwrap();
        let output = BufReader::new(process.stdout.take().unwrap());
        let mut session = Self { process, input, output, folder };
        let hello = session.request(
            1,
            "initialize",
            json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}),
        );
        assert_eq!(hello["result"]["serverInfo"]["name"], "tgbot-mcp");
        session.write(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        session
    }

    fn write(&mut self, message: &Value) {
        writeln!(self.input, "{message}").unwrap();
    }

    fn request(&mut self, id: i32, method: &str, params: Value) -> Value {
        self.write(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

#[test]
fn an_agent_can_list_the_tools() {
    let mut session = Session::start("list");
    let reply = session.request(2, "tools/list", json!({}));
    let tools = reply["result"]["tools"].as_array().unwrap();
    let names: Vec<_> = tools.iter().map(|tool| tool["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["tg_look", "tg_press", "tg_send"]);
    assert_eq!(tools[0]["annotations"]["readOnlyHint"], true);
    assert_eq!(tools[1]["inputSchema"]["required"], json!(["chat", "message_id"]));
}

#[test]
fn a_missing_login_tells_the_agent_what_to_do() {
    let mut session = Session::start("login");
    let reply = session.request(2, "tools/call", json!({"name": "tg_look", "arguments": {"chat": "private"}}));
    assert_eq!(reply["result"]["isError"], true);
    assert!(reply["result"]["content"][0]["text"].as_str().unwrap().contains("tgbot-mcp login"));
}
