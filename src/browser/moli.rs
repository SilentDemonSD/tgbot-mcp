use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;
use tokio::time::{Instant, sleep, sleep_until, timeout};

use crate::error::{Failure, Result};

const START_LIMIT: Duration = Duration::from_secs(10);
const IDLE_LIMIT: Duration = Duration::from_secs(600);
const SAVE_TIME: Duration = Duration::from_secs(5);
const NOWHERE: &str = "http://127.0.0.1:9";
const TELEGRAM: &str = "web.telegram.org";
const ADDRESS: &str = "127.0.0.1:";

struct Running {
    process: Child,
    port: u16,
    used: Instant,
    process_file: PathBuf,
}

impl Running {
    async fn stop(mut self) {
        sleep_until(self.used + SAVE_TIME).await;
        let _ = self.process.kill().await;
        let _ = tokio::fs::remove_file(&self.process_file).await;
    }
}

pub struct Moli {
    program: PathBuf,
    profile: PathBuf,
    process_file: PathBuf,
    running: Arc<Mutex<Option<Running>>>,
}

impl Moli {
    pub fn new(program: PathBuf, profile: PathBuf) -> Self {
        Self { program, process_file: profile.with_extension("pid"), profile, running: Arc::default() }
    }

    pub async fn running_port(&self) -> Option<u16> {
        let mut running = self.running.lock().await;
        let server = running.as_mut()?;
        if !matches!(server.process.try_wait(), Ok(None)) {
            *running = None;
            return None;
        }
        server.used = Instant::now();
        Some(server.port)
    }

    pub async fn start(&self) -> Result<u16> {
        let mut running = self.running.lock().await;
        if let Some(server) = running.take() {
            server.stop().await;
        }
        let (process, port) = match self.launch().await {
            Err(failure) if failure.to_string().contains("already locked") => {
                self.end_leftover().await;
                self.launch().await?
            }
            launched => launched?,
        };
        if let Some(id) = process.id() {
            let saved = tokio::fs::write(&self.process_file, id.to_string()).await;
            saved.map_err(|error| Failure::new(error, "Check that data_dir is writable."))?;
        }
        *running = Some(Running { process, port, used: Instant::now(), process_file: self.process_file.clone() });
        tokio::spawn(Self::stop_when_idle(self.running.clone(), port));
        Ok(port)
    }

    async fn launch(&self) -> Result<(Child, u16)> {
        let mut command = Command::new(&self.program);
        for (name, _) in std::env::vars_os() {
            let upper = name.to_string_lossy().to_ascii_uppercase();
            if upper.starts_with("MOLI_") || upper.ends_with("_PROXY") {
                command.env_remove(name);
            }
        }
        let mut process = command
            .args(["serve", "--lazy", "--image", "--font", "--block-host-file-access", "--port", "0"])
            .args(["--http-proxy", NOWHERE, "--http-no-proxy", TELEGRAM, "--profile-dir"])
            .arg(&self.profile)
            .current_dir(self.profile.parent().unwrap_or(Path::new(".")))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| Failure::new(format!("Cannot start Moli: {error}"), "Check `browser.program`."))?;
        let mut log = BufReader::new(process.stderr.take().expect("stderr is piped")).lines();
        let mut seen = String::new();
        let port = timeout(START_LIMIT, async {
            while let Ok(Some(line)) = log.next_line().await {
                if let Some(port) = Self::port(&line) {
                    return Some(port);
                }
                seen.push_str(&line);
            }
            None
        })
        .await
        .ok()
        .flatten()
        .ok_or_else(|| Failure::new(format!("Moli did not start: {seen}"), "Check `browser.program`."))?;
        tokio::spawn(async move { while let Ok(Some(_)) = log.next_line().await {} });
        Ok((process, port))
    }

    fn port(line: &str) -> Option<u16> {
        let (_, port) = line.split_once("listening")?.1.split_once(ADDRESS)?;
        port.split(|letter: char| !letter.is_ascii_digit()).next()?.parse().ok()
    }

    async fn end_leftover(&self) {
        let Ok(id) = tokio::fs::read_to_string(&self.process_file).await else { return };
        if id.parse::<u32>().is_err() {
            return;
        }
        let mut command = Command::new(if cfg!(windows) { "taskkill" } else { "kill" });
        command.args(if cfg!(windows) { &["/F", "/PID"][..] } else { &["-9"][..] }).arg(id);
        let _ = command.stdin(Stdio::null()).output().await;
        sleep(Duration::from_millis(300)).await;
    }

    async fn stop_when_idle(running: Arc<Mutex<Option<Running>>>, port: u16) {
        let mut until = Instant::now() + IDLE_LIMIT;
        loop {
            sleep_until(until).await;
            let mut server = running.lock().await;
            match server.as_ref().filter(|server| server.port == port).map(|server| server.used + IDLE_LIMIT) {
                None => return,
                Some(limit) if limit > Instant::now() => until = limit,
                Some(_) => {
                    if let Some(server) = server.take() {
                        server.stop().await;
                    }
                    return;
                }
            }
        }
    }

    pub async fn stop(&self) {
        if let Some(server) = self.running.lock().await.take() {
            server.stop().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_port_is_read_from_the_coloured_log() {
        let line = "\u{1b}[32m INFO\u{1b}[0m protocol server listening \u{1b}[3maddr\u{1b}[0m=\u{1b}[0m127.0.0.1:8317";
        assert_eq!(Moli::port(line), Some(8317));
        assert_eq!(Moli::port("proxy http://127.0.0.1:9"), None);
    }
}
