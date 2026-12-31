mod command;
mod login_code;
mod moli;
mod route;

use std::path::PathBuf;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use tokio::sync::Mutex;
use tokio::time::{sleep, timeout};

use crate::config::Config;
use crate::error::{Failure, Result};
use command::AgentBrowser;
use login_code::LoginCode;
pub use route::{Route, Shot};

const LOGIN_WAIT: Duration = Duration::from_secs(300);
const LOGIN_CHECK: Duration = Duration::from_secs(1);
const ACCOUNT_FILE: &str = "tgbot-mcp-account";
const WINDOWLESS_LOGIN_WAIT: Duration = Duration::from_secs(60);
const APPROVE_ATTEMPTS: usize = 3;
const HOME: &str = "https://web.telegram.org/k/";
const ON_TELEGRAM_WEB: &str = "location.origin === 'https://web.telegram.org'";
const LOGGED_IN: &str = "!!document.querySelector('#page-chats') && document.body.innerText.trim().length > 0 && !document.body.classList.contains('has-auth-pages')";
const ON_LOGIN_PAGE: &str = "document.body.classList.contains('has-auth-pages') && document.body.innerText.trim().length > 0 && !localStorage.getItem('user_auth')";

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
    profile: PathBuf,
    login_wait: Duration,
    picture_path: PathBuf,
    setup: [Vec<String>; 2],
    page: Mutex<()>,
}

impl Camera {
    pub fn new(config: &Config) -> Self {
        let words = |items: &[&str]| items.iter().map(|item| item.to_string()).collect::<Vec<_>>();
        let (width, height) = (config.browser.width.to_string(), config.browser.height.to_string());
        let scheme = if config.browser.dark { "dark" } else { "light" };
        let login_wait = if config.browser.has_window() { LOGIN_WAIT } else { WINDOWLESS_LOGIN_WAIT };
        let profile = config.data_dir.join(config.browser.profile_name());
        Self {
            browser: AgentBrowser::new(&config.browser, profile.clone()),
            profile,
            login_wait,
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
        commands.push(words(&["screenshot", &selector, &path]));
        let steps = self.browser.batch(&commands).await?;
        if steps.get(4).is_some_and(|step| step.is_true()) {
            return Err(Failure::new("Telegram Web is not logged in", "Ask the user to run `tgbot-mcp login`."));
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
        let _ = tokio::fs::remove_file(&self.picture_path).await;
        Ok(Picture { png_base64: STANDARD.encode(bytes) })
    }

    pub async fn login(&self, account: i64, approve: impl AsyncFn(Vec<u8>) -> Result<()>) -> Result<()> {
        let _page = self.page.lock().await;
        self.browser.close().await?;
        self.forget_other_account(account).await?;
        let result = timeout(self.login_wait, self.log_in(approve)).await.unwrap_or_else(|_| {
            Err(Failure::new(
                "The web login was not finished",
                "Run `tgbot-mcp login` again. An account with a two-step password needs a browser with a window.",
            ))
        });
        self.browser.close().await?;
        result?;
        tokio::fs::write(self.profile.join(ACCOUNT_FILE), account.to_string())
            .await
            .map_err(|error| Failure::new(error, "Check that data_dir is writable."))
    }

    async fn forget_other_account(&self, account: i64) -> Result<()> {
        let failed = |error: std::io::Error| {
            Failure::new(
                format!("An old Telegram Web login could not be removed: {error}"),
                "Close its browser window, then retry.",
            )
        };
        let Some(folder) = self.profile.parent().filter(|folder| folder.exists()) else { return Ok(()) };
        let mut entries = tokio::fs::read_dir(folder).await.map_err(failed)?;
        while let Some(entry) = entries.next_entry().await.map_err(failed)? {
            let path = entry.path();
            let known = tokio::fs::read_to_string(path.join(ACCOUNT_FILE)).await.ok();
            let is_other = known.as_ref().is_some_and(|known| *known != account.to_string());
            if is_other || (known.is_none() && path == self.profile) {
                tokio::fs::remove_dir_all(path).await.map_err(failed)?;
            }
        }
        Ok(())
    }

    async fn log_in(&self, approve: impl AsyncFn(Vec<u8>) -> Result<()>) -> Result<()> {
        self.browser.batch_in_window(&[vec!["open".into(), HOME.into()]]).await?;
        let checks = [ON_TELEGRAM_WEB, LOGGED_IN, LoginCode::READ].map(|check| vec!["eval".into(), check.into()]);
        let mut attempts = APPROVE_ATTEMPTS;
        loop {
            let steps = self.browser.batch_in_window(&checks).await?;
            let [on_page, logged_in, code] = steps.as_slice() else {
                return Err(Failure::new("The login window stopped answering", "Run `tgbot-mcp login` again."));
            };
            if !on_page.is_true() {
                return Err(Failure::new("The login window was closed", "Run `tgbot-mcp login` again."));
            }
            if logged_in.is_true() {
                return Ok(());
            }
            if attempts > 0
                && let Some(token) = LoginCode::decode(code.text()).and_then(|code| code.token())
            {
                attempts -= 1;
                match approve(token).await {
                    Ok(()) => attempts = 0,
                    Err(failure) if attempts == 0 => eprintln!("{failure}"),
                    Err(_) => {}
                }
            }
            sleep(LOGIN_CHECK).await;
        }
    }

    pub async fn close(&self) {
        let _page = self.page.lock().await;
        if let Err(error) = self.browser.close().await {
            eprintln!("browser did not close: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_logins_of_another_account_are_removed() {
        let folder = std::env::temp_dir().join(format!("tgbot-mcp-forget-{}", std::process::id()));
        for (name, account) in [("browser", Some("1")), ("browser-moli", Some("2")), ("browser-photos", None)] {
            std::fs::create_dir_all(folder.join(name)).unwrap();
            if let Some(account) = account {
                std::fs::write(folder.join(name).join(ACCOUNT_FILE), account).unwrap();
            }
        }
        let text = format!(
            "api_id = 1\napi_hash = \"x\"\ndata_dir = '{}'\nchats = {{ private = \"@bot\" }}\n",
            folder.display()
        );
        Camera::new(&Config::parse(&text).unwrap()).forget_other_account(1).await.unwrap();
        let left = ["browser", "browser-moli", "browser-photos"].map(|name| folder.join(name).exists());
        std::fs::remove_dir_all(folder).unwrap();
        assert_eq!(left, [true, false, true]);
    }
}
