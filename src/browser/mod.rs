mod command;
mod login_code;
mod moli;
mod route;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use tokio::sync::Mutex;
use tokio::time::{sleep, timeout};

use crate::config::Config;
use crate::error::{Failure, Result};
use command::{AgentBrowser, Step};
use login_code::LoginCode;
pub use route::{Route, Shot};

const LOGIN_WAIT: Duration = Duration::from_secs(300);
const LOGIN_CHECK: Duration = Duration::from_secs(1);
const ACCOUNT_FILE: &str = "tgbot-mcp-account";
const WINDOWLESS_LOGIN_WAIT: Duration = Duration::from_secs(60);
const PAGE: &str = include_str!("page.js");
const AWAY: &str = "Telegram Web is not open";
const NEEDS_LOGIN: &str = "needs login";
const NEEDS_HEIGHT: &str = "needs height ";
const QUICK_LIMIT: &str = "3000";
const OPEN_LIMIT: &str = "15000";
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
    size: [String; 2],
    scheme: &'static str,
    page: Mutex<()>,
    is_open: AtomicBool,
    turns: AtomicU64,
}

impl Camera {
    pub fn new(config: &Config) -> Self {
        let login_wait = if config.browser.has_window() { LOGIN_WAIT } else { WINDOWLESS_LOGIN_WAIT };
        let profile = config.data_dir.join(config.browser.profile_name());
        Self {
            browser: AgentBrowser::new(&config.browser, profile.clone()),
            profile,
            login_wait,
            picture_path: config.data_dir.join("picture.png"),
            size: [config.browser.width.to_string(), config.browser.height.to_string()],
            scheme: if config.browser.dark { "dark" } else { "light" },
            page: Mutex::new(()),
            is_open: AtomicBool::default(),
            turns: AtomicU64::default(),
        }
    }

    pub async fn prepare(&self, route: &Route) {
        let _page = self.page.lock().await;
        let mut commands = self.opening(&route.newest_url()).to_vec();
        commands.insert(0, self.sized(&self.size[1], "2"));
        let opened = self.browser.batch(&commands).await;
        self.is_open.store(opened.is_ok_and(|steps| steps.iter().all(|step| step.success)), Ordering::Relaxed);
    }

    pub async fn capture(&self, route: &Route, shot: Shot) -> Result<Picture> {
        let _page = self.page.lock().await;
        let mut taken = Err(Failure::new(AWAY, ""));
        if self.is_open.load(Ordering::Relaxed) {
            taken = self.take(route, shot, false).await;
        }
        if taken.is_err() {
            taken = self.take(route, shot, true).await;
        }
        self.is_open.store(taken.is_ok(), Ordering::Relaxed);
        taken?;
        let bytes = tokio::fs::read(&self.picture_path)
            .await
            .map_err(|error| Failure::new(format!("Cannot read the picture: {error}"), "Retry once."))?;
        let _ = tokio::fs::remove_file(&self.picture_path).await;
        Ok(Picture { png_base64: STANDARD.encode(bytes) })
    }

    async fn take(&self, route: &Route, shot: Shot, open: bool) -> Result<()> {
        let mut commands = vec![self.sized(&self.size[1], "2")];
        if open {
            commands.extend(self.opening(&route.url()));
        }
        commands.extend(self.shooting(route, shot, if open { OPEN_LIMIT } else { QUICK_LIMIT }, true));
        let steps = self.browser.batch(&commands).await?;
        let Some(height) = steps.iter().find_map(Self::needed_height) else { return Self::check(&steps) };
        let mut commands = vec![self.sized(&height, "1")];
        commands.extend(self.shooting(route, shot, OPEN_LIMIT, false));
        Self::check(&self.browser.batch(&commands).await?)
    }

    fn words(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    fn sized(&self, height: &str, scale: &str) -> Vec<String> {
        Self::words(&["set", "viewport", &self.size[0], height, scale])
    }

    fn opening(&self, url: &str) -> [Vec<String>; 3] {
        [
            Self::words(&["set", "media", self.scheme, "reduced-motion"]),
            Self::words(&["open", url]),
            Self::words(&["eval", PAGE]),
        ]
    }

    fn shooting(&self, route: &Route, shot: Shot, limit: &str, may_grow: bool) -> [Vec<String>; 3] {
        let input = route.page_input(self.turns.fetch_add(1, Ordering::Relaxed), may_grow);
        let frame = match shot {
            Shot::Message => format!("tgbot.frame({input})"),
            Shot::Chat => "true".into(),
        };
        let ready = format!("!window.tgbot || ({ON_LOGIN_PAGE}) || tgbot.ready({input})");
        let check = format!(
            "if (!window.tgbot) throw new Error('{AWAY}'); if ({ON_LOGIN_PAGE}) throw new Error('{NEEDS_LOGIN}'); {frame}"
        );
        [
            Self::words(&["wait", "--fn", &ready, "--timeout", limit]),
            Self::words(&["eval", &check]),
            Self::words(&["screenshot", Route::selector(shot), &self.picture_path.to_string_lossy()]),
        ]
    }

    fn needed_height(step: &Step) -> Option<String> {
        let (_, rest) = step.error.as_deref()?.split_once(NEEDS_HEIGHT)?;
        rest.split_once(';').map(|(height, _)| height.into())
    }

    fn check(steps: &[Step]) -> Result<()> {
        let Some(failed) = steps.iter().find(|step| !step.success) else { return Ok(()) };
        let reason = failed.error.as_deref().unwrap_or("unknown error");
        if reason.contains(NEEDS_LOGIN) {
            return Err(Failure::new("Telegram Web is not logged in", "Ask the user to run `tgbot-mcp login`."));
        }
        Err(Failure::new(
            format!("Telegram Web could not show the message: {reason}"),
            "Use the structure for now, or retry with picture set to `chat`.",
        ))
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
        self.is_open.store(false, Ordering::Relaxed);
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
