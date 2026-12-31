use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::sync::Mutex;
use tokio::time::{Instant, timeout};

use super::moli::Moli;
use crate::config::{BrowserConfig, Engine};
use crate::error::{Failure, Result};

const SESSION: &str = "tgbot-mcp";
const MOLI_SESSION: &str = "tgbot-mcp-moli";
const VISIBLE_IDLE_LIMIT: &str = "1h";
const HIDDEN_IDLE_LIMIT: &str = "10m";
const MOLI_STEP_LIMIT: &str = "12000";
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

    fn is_stalled_load(&self) -> bool {
        let stalls = ["waiting for load state", "waiting for the page to start navigating"];
        self.error.as_deref().is_some_and(|error| stalls.iter().any(|stall| error.contains(stall)))
    }

    fn lost_its_reply(&self) -> bool {
        self.error.as_deref().is_some_and(|error| error.contains("no response came back"))
    }

    pub fn text(&self) -> &str {
        self.result.get("result").and_then(Value::as_str).unwrap_or_default()
    }
}

pub struct AgentBrowser {
    command: String,
    visible: bool,
    has_window: bool,
    program: Option<PathBuf>,
    profile: PathBuf,
    moli: Option<Moli>,
    loses_size_reply: AtomicBool,
    port_closed: Mutex<Option<Instant>>,
}

impl AgentBrowser {
    pub fn new(config: &BrowserConfig, profile: PathBuf) -> Self {
        Self {
            command: config.command.clone(),
            visible: config.is_visible(),
            has_window: config.has_window(),
            program: config.program.clone(),
            moli: config
                .program
                .clone()
                .filter(|_| config.engine() == Engine::Moli)
                .map(|program| Moli::new(program, profile.clone())),
            profile,
            loses_size_reply: AtomicBool::default(),
            port_closed: Mutex::default(),
        }
    }

    fn agent(&self) -> Command {
        let mut command = Command::new(&self.command);
        for (name, _) in std::env::vars_os().filter(|(name, _)| Self::is_browser_setting(name)) {
            command.env_remove(name);
        }
        if let Some(folder) = self.profile.parent() {
            command.current_dir(folder);
        }
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
        command
    }

    fn chrome(&self, visible: bool) -> Command {
        let mut command = self.agent();
        command
            .args(["--session", SESSION, "--profile"])
            .arg(&self.profile)
            .args(["--idle-timeout", if visible { VISIBLE_IDLE_LIMIT } else { HIDDEN_IDLE_LIMIT }])
            .args(["--headed", if visible { "true" } else { "false" }])
            .env("AGENT_BROWSER_ARGS", CHROME_ARGS);
        if let Some(program) = &self.program {
            command.arg("--executable-path").arg(program);
        }
        command
    }

    fn command(&self, visible: bool, moli: Option<u16>) -> Command {
        let Some(port) = moli else { return self.chrome(visible) };
        let mut command = self.agent();
        command
            .args(["--session", MOLI_SESSION, "--idle-timeout", HIDDEN_IDLE_LIMIT, "--cdp", &port.to_string()])
            .env("AGENT_BROWSER_DEFAULT_TIMEOUT", MOLI_STEP_LIMIT);
        command
    }

    async fn moli_port(&self) -> Result<Option<u16>> {
        let Some(moli) = &self.moli else { return Ok(None) };
        if let Some(port) = moli.running_port().await {
            return Ok(Some(port));
        }
        self.close_session().await?;
        moli.start().await.map(Some)
    }

    fn is_browser_setting(name: &OsStr) -> bool {
        name.to_string_lossy().to_ascii_uppercase().starts_with("AGENT_BROWSER_")
    }

    async fn close_control_port(&self, mut command: Command) -> Result<()> {
        let mut closed = self.port_closed.lock().await;
        if closed.is_none_or(|used| used.elapsed() > PORT_STAYS_CLOSED) {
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
        let steps = self.batch_once(self.visible, commands).await?;
        let Some(failed) = steps.first().filter(|step| !step.success) else { return Ok(steps) };
        if failed.lost_its_reply() && !self.loses_size_reply.swap(true, Ordering::Relaxed) {
            return self.batch_once(self.visible, commands).await;
        }
        if self.moli.is_some() {
            self.close().await?;
            return self.batch_once(false, commands).await;
        }
        let mut relaunch = self.chrome(self.visible);
        relaunch.arg("--relaunch");
        self.batch_in(relaunch, commands).await
    }

    async fn batch_once(&self, visible: bool, commands: &[Vec<String>]) -> Result<Vec<Step>> {
        let port = self.moli_port().await?;
        self.close_control_port(self.command(visible, port)).await?;
        let sized = commands.split_first().filter(|_| self.loses_size_reply.load(Ordering::Relaxed));
        let Some((size @ [_, _, width, height, scale], rest)) = sized.map(|(size, rest)| (size.as_slice(), rest))
        else {
            return self.batch_past_stall(visible, port, commands).await;
        };
        self.batch_in(self.command(visible, port), &[size.to_vec()]).await?;
        let applied = format!(
            "innerWidth === {width} && innerHeight === {height} && Math.abs(devicePixelRatio - {scale}) < 0.01"
        );
        let mut checked = vec![["wait", "--fn", &applied, "--timeout", "2000"].map(String::from).to_vec()];
        checked.extend_from_slice(rest);
        self.batch_past_stall(visible, port, &checked).await
    }

    async fn batch_past_stall(&self, visible: bool, port: Option<u16>, commands: &[Vec<String>]) -> Result<Vec<Step>> {
        let steps = self.batch_in(self.command(visible, port), commands).await?;
        if port.is_none() || !steps.iter().any(Step::is_stalled_load) {
            return Ok(steps);
        }
        self.batch_in(self.command(visible, port), commands).await
    }

    async fn batch_in(&self, mut command: Command, commands: &[Vec<String>]) -> Result<Vec<Step>> {
        let input = serde_json::to_vec(commands).map_err(|error| Failure::new(error, "Report this as a bug."))?;
        command.args(["batch", "--bail", "--json"]);
        let output = self.run(command, input).await?;
        Self::parse(&output)
    }

    pub async fn batch_in_window(&self, commands: &[Vec<String>]) -> Result<Vec<Step>> {
        self.batch_once(self.has_window, commands).await
    }

    async fn close_session(&self) -> Result<()> {
        let mut command = if self.moli.is_some() { self.agent() } else { self.chrome(self.visible) };
        if self.moli.is_some() {
            command.args(["--session", MOLI_SESSION]);
        }
        command.arg("close");
        *self.port_closed.lock().await = None;
        self.run(command, Vec::new()).await.map(drop)
    }

    pub async fn close(&self) -> Result<()> {
        let closed = self.close_session().await;
        if let Some(moli) = &self.moli {
            moli.stop().await;
        }
        closed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_stalled_load_is_repeated() {
        let failed = |error: &str| Step { success: false, error: Some(error.into()), result: Value::Null };
        assert!(failed("Timed out after 12000ms waiting for load state 'load'").is_stalled_load());
        assert!(failed("Timed out after 300ms waiting for the page to start navigating").is_stalled_load());
        assert!(!failed("Element not found").is_stalled_load());
    }

    #[test]
    fn browser_settings_are_recognized_in_any_case() {
        for name in ["AGENT_BROWSER_INIT_SCRIPTS", "agent_browser_init_scripts"] {
            assert!(AgentBrowser::is_browser_setting(OsStr::new(name)));
        }
        assert!(!AgentBrowser::is_browser_setting(OsStr::new("PATH")));
    }
}
