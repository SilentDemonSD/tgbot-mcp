mod command;
mod route;

use std::path::PathBuf;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use tokio::sync::Mutex;

use crate::config::Config;
use crate::error::{Failure, Result};
use command::AgentBrowser;
pub use route::{Route, Shot};

const LOGIN_WAIT: Duration = Duration::from_secs(300);
const HOME: &str = "https://web.telegram.org/k/";
const LOGGED_IN: &str = "!!document.querySelector('#page-chats') && document.body.innerText.trim().length > 0 && !document.body.classList.contains('has-auth-pages')";
const ON_LOGIN_PAGE: &str = "document.body.classList.contains('has-auth-pages')";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub png_base64: String,
}

impl Picture {
    pub fn bytes(&self) -> Result<Vec<u8>> {
        STANDARD.decode(&self.png_base64).map_err(|error| Failure::new(error, "Take the picture again."))
    }
}

pub struct Camera {
    browser: AgentBrowser,
    picture_path: PathBuf,
    setup: [Vec<String>; 2],
    page: Mutex<()>,
}

impl Camera {
    pub fn new(config: &Config) -> Self {
        let words = |items: &[&str]| items.iter().map(|item| item.to_string()).collect::<Vec<_>>();
        let (width, height) = (config.browser.width.to_string(), config.browser.height.to_string());
        let scheme = if config.browser.dark { "dark" } else { "light" };
        Self {
            browser: AgentBrowser::new(
                &config.browser.command,
                config.browser.visible,
                config.data_dir.join("browser"),
            ),
            picture_path: config.data_dir.join("picture.png"),
            setup: [
                words(&["set", "viewport", &width, &height, "2"]),
                words(&["set", "media", scheme, "reduced-motion"]),
            ],
            page: Mutex::new(()),
        }
    }

    pub async fn capture(&self, route: &Route, shot: Shot) -> Result<Picture> {
        let _page = self.page.lock().await;
        let words = |items: &[&str]| items.iter().map(|item| item.to_string()).collect::<Vec<_>>();
        let path = self.picture_path.to_string_lossy().into_owned();
        let selector = route.selector(shot);
        let ready = format!("({ON_LOGIN_PAGE}) || ({})", route.ready());
        let mut commands = self.setup.to_vec();
        commands.extend([
            words(&["open", &route.url()]),
            words(&["wait", "--fn", &ready, "--timeout", "15000"]),
            words(&["eval", ON_LOGIN_PAGE]),
        ]);
        commands.push(match &selector {
            Some(selector) => words(&["screenshot", selector, &path]),
            None => words(&["screenshot", &path]),
        });
        let steps = self.browser.batch(&commands).await?;
        if steps.get(4).is_some_and(|step| step.is_true()) {
            return Err(Failure::new("Telegram Web is not logged in", "Ask the user to run `tgbot-mcp login-web`."));
        }
        if let Some(failed) = steps.iter().find(|step| !step.success) {
            return Err(Failure::new(
                format!(
                    "Telegram Web could not show the message: {}",
                    failed.error.as_deref().unwrap_or("unknown error")
                ),
                "Use the structure for now, or retry with picture set to `chat`.",
            ));
        }
        let bytes = tokio::fs::read(&self.picture_path)
            .await
            .map_err(|error| Failure::new(format!("Cannot read the picture: {error}"), "Retry once."))?;
        Ok(Picture { png_base64: STANDARD.encode(bytes) })
    }

    pub async fn login(&self) -> Result<()> {
        let _page = self.page.lock().await;
        self.browser.close().await?;
        let result = self.browser.wait_in_window(HOME, LOGGED_IN, LOGIN_WAIT).await;
        self.browser.close().await?;
        result
    }

    pub async fn close(&self) {
        let _page = self.page.lock().await;
        if let Err(error) = self.browser.close().await {
            eprintln!("browser did not close: {error}");
        }
    }
}
