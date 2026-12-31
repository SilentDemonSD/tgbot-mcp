use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use rmcp::ServiceExt;
use rmcp::transport::stdio;
use tgbot_mcp::browser::Camera;
use tgbot_mcp::config::Config;
use tgbot_mcp::error::{Failure, Result};
use tgbot_mcp::server::TelegramUiServer;
use tgbot_mcp::telegram::Telegram;
use tgbot_mcp::tester::{PictureMode, Tester};

const USAGE: &str = "Usage: tgbot-mcp <serve|login|probe> [--config <path>]";
const PROBE_MESSAGES: usize = 5;

struct App {
    command: String,
    config: PathBuf,
}

impl App {
    fn parse(arguments: impl IntoIterator<Item = String>) -> Result<Self> {
        let mut arguments = arguments.into_iter();
        let command = arguments.next().ok_or_else(|| Failure::new("No command given", USAGE))?;
        let config = match (arguments.next().as_deref(), arguments.next()) {
            (None, _) => Config::default_path()?,
            (Some("--config"), Some(path)) => PathBuf::from(path),
            _ => return Err(Failure::new("Unknown arguments", USAGE)),
        };
        Ok(Self { command, config })
    }

    async fn run(&self) -> Result<()> {
        let command = self.command.as_str();
        if !["serve", "login", "probe"].contains(&command) {
            return Err(Failure::new(format!("Unknown command `{command}`"), USAGE));
        }
        let config = Config::load(&self.config).await?;
        match command {
            "serve" => Self::serve(config).await,
            "login" => Self::login(config).await,
            _ => Self::probe(config).await,
        }
    }

    async fn login(config: Config) -> Result<()> {
        let telegram = Telegram::login(&config).await?;
        let result = Self::login_web(&config, &telegram).await;
        telegram.close().await;
        result
    }

    async fn login_web(config: &Config, telegram: &Telegram) -> Result<()> {
        let (account, name) = telegram.account().await?;
        println!("Logged in as {name}.");
        println!("Logging in Telegram Web with the same account.");
        if config.browser.has_window() {
            println!("If it asks for your password, type it in the window.");
        }
        Camera::new(config).login(account, async |token| telegram.approve_web_login(token).await).await?;
        println!("Done. You don't need to log in again.");
        Ok(())
    }

    async fn serve(config: Config) -> Result<()> {
        let server = TelegramUiServer::new(config);
        let failed = |error: String| Failure::new(format!("MCP server stopped: {error}"), "Restart the MCP client.");
        let running = server.clone().serve(stdio()).await.map_err(|error| failed(error.to_string()))?;
        let stopped = running.waiting().await.map_err(|error| failed(error.to_string()));
        server.close().await;
        stopped.map(drop)
    }

    async fn probe(config: Config) -> Result<()> {
        let folder = config.data_dir.join("probe");
        let tester = Tester::connect(&config).await?;
        let result = Self::probe_chats(&tester, &folder).await;
        tester.close().await;
        result
    }

    async fn probe_chats(tester: &Tester, folder: &Path) -> Result<()> {
        let unwritable = |error: std::io::Error| Failure::new(error, "Check that data_dir is writable.");
        tokio::fs::create_dir_all(folder).await.map_err(unwritable)?;
        let mut failures = 0;
        for chat in tester.chats() {
            let name = chat.topic.map_or(chat.alias.clone(), |topic| format!("{}-{topic}", chat.alias));
            let started = Instant::now();
            let looked = tester.look(&chat.alias, chat.topic, None, PROBE_MESSAGES, PictureMode::Message).await;
            let elapsed = started.elapsed().as_millis();
            let view = match looked {
                Ok(view) => view,
                Err(failure) => {
                    failures += 1;
                    println!("FAIL {name} {elapsed} ms: {failure}");
                    continue;
                }
            };
            let json = serde_json::to_vec_pretty(&view.screen)
                .map_err(|error| Failure::new(error, "Report this as a bug."))?;
            tokio::fs::write(folder.join(format!("{name}.json")), json).await.map_err(unwritable)?;
            match (&view.picture, &view.screen.picture_error) {
                (Some(picture), _) => {
                    tokio::fs::write(folder.join(format!("{name}.png")), picture.bytes()?).await.map_err(unwritable)?;
                    println!("OK   {name} {elapsed} ms, {} messages", view.screen.messages.len());
                }
                (None, error) => {
                    failures += 1;
                    println!("FAIL {name} {elapsed} ms, no picture: {}", error.as_deref().unwrap_or("unknown"));
                }
            }
        }
        println!("Saved in {}", folder.display());
        if failures == 0 {
            Ok(())
        } else {
            Err(Failure::new(format!("{failures} chats failed"), "See the lines above."))
        }
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let result = match App::parse(std::env::args().skip(1)) {
        Ok(app) => app.run().await,
        Err(failure) => Err(failure),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            eprintln!("{failure}");
            ExitCode::FAILURE
        }
    }
}
