use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::sync::Mutex;
use tokio::time::{Instant, timeout};

use crate::config::BrowserConfig;
use crate::error::{Failure, Result};

const SESSION: &str = "tgbot-mcp";
const VISIBLE_IDLE_LIMIT: &str = "1h";
const HIDDEN_IDLE_LIMIT: &str = "10m";
const CHROME_ARGS: &str = "--disable-gpu
--disable-extensions
--disable-component-extensions-with-background-pages
--disable-background-networking
--disable-component-update
--disable-sync
--renderer-process-limit=1
--js-flags=--optimize-for-size
--disable-features=SpareRendererForSitePerProcess,Translate,OptimizationHints,MediaRouter
--host-resolver-rules=MAP * ~NOTFOUND , EXCLUDE web.telegram.org , EXCLUDE *.web.telegram.org";
const PORT_STAYS_CLOSED: Duration = Duration::from_secs(300);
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

    pub fn text(&self) -> &str {
        self.result.get("result").and_then(Value::as_str).unwrap_or_default()
    }
}

pub struct AgentBrowser {
    command: String,
    visible: bool,
    chrome: Option<PathBuf>,
    headless_shell: Option<PathBuf>,
    profile: PathBuf,
    port_closed: Mutex<Option<Instant>>,
}

impl AgentBrowser {
    pub fn new(config: &BrowserConfig, profile: PathBuf) -> Self {
        Self {
            command: config.command.clone(),
            visible: config.visible,
            chrome: config.chrome.clone(),
            headless_shell: config.headless_shell.clone(),
            profile,
            port_closed: Mutex::default(),
        }
    }

    fn command(&self, visible: bool) -> Command {
        let mut command = Command::new(&self.command);
        for (name, _) in std::env::vars_os().filter(|(name, _)| Self::is_browser_setting(name)) {
            command.env_remove(name);
        }
        if let Some(folder) = self.profile.parent() {
            command.current_dir(folder);
        }
        command
            .args(["--session", SESSION, "--profile"])
            .arg(&self.profile)
            .args(["--idle-timeout", if visible { VISIBLE_IDLE_LIMIT } else { HIDDEN_IDLE_LIMIT }])
            .args(["--headed", if visible { "true" } else { "false" }])
            .env("AGENT_BROWSER_ARGS", CHROME_ARGS)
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

    fn is_browser_setting(name: &OsStr) -> bool {
        name.to_string_lossy().to_ascii_uppercase().starts_with("AGENT_BROWSER_")
    }

    async fn close_control_port(&self, visible: bool) -> Result<()> {
        let mut closed = self.port_closed.lock().await;
        if closed.is_none_or(|used| used.elapsed() > PORT_STAYS_CLOSED) {
            let mut command = self.command(visible);
            command.args(["stream", "disable", "--json"]);
            let answer: Step = Self::parse(&self.run(command, Vec::new()).await?)?;
            let reason = answer.error.unwrap_or_default();
            if !answer.success && !reason.contains("not enabled") {
                return Err(Failure::new(
                    format!("The browser's control port could not be closed: {reason}"),
                    "Check the installed agent-browser version.",
                ));
            }
        }
        *closed = Some(Instant::now());
        Ok(())
    }

    fn parse<T: DeserializeOwned>(output: &[u8]) -> Result<T> {
        serde_json::from_slice(output).map_err(|error| {
            Failure::new(
                format!("Unexpected agent-browser output: {error}: {}", String::from_utf8_lossy(output).trim()),
                "Check the installed agent-browser version.",
            )
        })
    }

    async fn run(&self, mut command: Command, input: Vec<u8>) -> Result<Vec<u8>> {
        let install = "Check that agent-browser is installed and `browser.command` is right.";
        let mut child = command
            .spawn()
            .map_err(|error| Failure::new(format!("Cannot start {}: {error}", self.command), install))?;
        let finished = timeout(COMMAND_LIMIT, async {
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
        self.close_control_port(self.visible).await?;
        let steps = self.batch_in(self.command(self.visible), commands).await?;
        if steps.first().is_none_or(|step| step.success) {
            return Ok(steps);
        }
        let mut relaunch = self.command(self.visible);
        relaunch.arg("--relaunch");
        self.batch_in(relaunch, commands).await
    }

    async fn batch_in(&self, mut command: Command, commands: &[Vec<String>]) -> Result<Vec<Step>> {
        let input = serde_json::to_vec(commands).map_err(|error| Failure::new(error, "Report this as a bug."))?;
        command.args(["batch", "--bail", "--json"]);
        let output = self.run(command, input).await?;
        Self::parse(&output)
    }

    pub async fn batch_in_window(&self, commands: &[Vec<String>]) -> Result<Vec<Step>> {
        self.close_control_port(true).await?;
        self.batch_in(self.command(true), commands).await
    }

    pub async fn close(&self) -> Result<()> {
        let mut command = self.command(self.visible);
        command.arg("close");
        *self.port_closed.lock().await = None;
        self.run(command, Vec::new()).await.map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_settings_are_recognized_in_any_case() {
        for name in ["AGENT_BROWSER_INIT_SCRIPTS", "agent_browser_init_scripts"] {
            assert!(AgentBrowser::is_browser_setting(OsStr::new(name)));
        }
        assert!(!AgentBrowser::is_browser_setting(OsStr::new("PATH")));
    }
}
