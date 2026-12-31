use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::time::timeout;

use crate::config::BrowserConfig;
use crate::error::{Failure, Result};

const SESSION: &str = "tgbot-mcp";
const VISIBLE_IDLE_LIMIT: &str = "1h";
const HIDDEN_IDLE_LIMIT: &str = "10m";
const LEAN_CHROME: &str = "--disable-gpu
--disable-extensions
--disable-component-extensions-with-background-pages
--disable-background-networking
--disable-component-update
--disable-sync
--renderer-process-limit=1
--js-flags=--optimize-for-size
--disable-features=SpareRendererForSitePerProcess,Translate,OptimizationHints,MediaRouter";
const COMMAND_LIMIT: Duration = Duration::from_secs(45);

#[derive(Debug, Clone, Deserialize)]
pub struct Step {
    pub success: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub result: Value,
}

impl Step {
    pub fn is_true(&self) -> bool {
        self.result.get("result") == Some(&Value::Bool(true))
    }
}

pub struct AgentBrowser {
    command: String,
    visible: bool,
    chrome: Option<PathBuf>,
    headless_shell: Option<PathBuf>,
    profile: PathBuf,
}

impl AgentBrowser {
    pub fn new(config: &BrowserConfig, profile: PathBuf) -> Self {
        Self {
            command: config.command.clone(),
            visible: config.visible,
            chrome: config.chrome.clone(),
            headless_shell: config.headless_shell.clone(),
            profile,
        }
    }

    fn command(&self, visible: bool) -> Command {
        let mut command = Command::new(&self.command);
        command
            .args(["--session", SESSION, "--profile"])
            .arg(&self.profile)
            .args(["--idle-timeout", if visible { VISIBLE_IDLE_LIMIT } else { HIDDEN_IDLE_LIMIT }])
            .args(["--headed", if visible { "true" } else { "false" }])
            .env("AGENT_BROWSER_ARGS", LEAN_CHROME)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let hidden = self.headless_shell.as_ref().filter(|_| !visible);
        if let Some(program) = hidden.or(self.chrome.as_ref()) {
            command.arg("--executable-path").arg(program);
        }
        command
    }

    async fn run(&self, mut command: Command, input: Vec<u8>, limit: Duration) -> Result<Vec<u8>> {
        let install = "Check that agent-browser is installed and `browser.command` is right.";
        let mut child = command
            .spawn()
            .map_err(|error| Failure::new(format!("Cannot start {}: {error}", self.command), install))?;
        let finished = timeout(limit, async {
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(&input).await?;
            }
            child.wait_with_output().await
        })
        .await
        .map_err(|_| Failure::new("The browser did not answer in time", "Retry once."))?
        .map_err(|error| Failure::new(format!("agent-browser failed: {error}"), install))?;
        if finished.stdout.is_empty() && !finished.status.success() {
            return Err(Failure::new(String::from_utf8_lossy(&finished.stderr).trim(), install));
        }
        Ok(finished.stdout)
    }

    pub async fn batch(&self, commands: &[Vec<String>]) -> Result<Vec<Step>> {
        let steps = self.batch_in(self.command(self.visible), commands, COMMAND_LIMIT).await?;
        if steps.first().is_none_or(|step| step.success) {
            return Ok(steps);
        }
        let mut relaunch = self.command(self.visible);
        relaunch.arg("--relaunch");
        self.batch_in(relaunch, commands, COMMAND_LIMIT).await
    }

    async fn batch_in(&self, mut command: Command, commands: &[Vec<String>], limit: Duration) -> Result<Vec<Step>> {
        let input = serde_json::to_vec(commands).map_err(|error| Failure::new(error, "Report this as a bug."))?;
        command.args(["batch", "--bail", "--json"]);
        let output = self.run(command, input, limit).await?;
        serde_json::from_slice(&output).map_err(|error| {
            Failure::new(
                format!("Unexpected agent-browser output: {error}: {}", String::from_utf8_lossy(&output).trim()),
                "Check the installed agent-browser version.",
            )
        })
    }

    pub async fn wait_in_window(&self, url: &str, condition: &str, limit: Duration) -> Result<()> {
        let wait = ["wait", "--fn", condition, "--timeout", &limit.as_millis().to_string()].map(String::from).to_vec();
        let commands = [vec!["open".into(), url.into()], wait];
        let steps = self.batch_in(self.command(true), &commands, limit + COMMAND_LIMIT).await?;
        match steps.iter().find(|step| !step.success) {
            None => Ok(()),
            Some(_) => Err(Failure::new("The web login was not finished", "Run `tgbot-mcp login-web` again.")),
        }
    }

    pub async fn close(&self) -> Result<()> {
        let mut command = self.command(self.visible);
        command.arg("close");
        self.run(command, Vec::new(), COMMAND_LIMIT).await.map(drop)
    }
}
