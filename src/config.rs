use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;

use crate::error::{Failure, Result};

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub api_id: i32,
    pub api_hash: String,
    pub data_dir: PathBuf,
    #[serde(default)]
    pub upload_dirs: Vec<PathBuf>,
    #[serde(default = "Config::default_reply_timeout_ms")]
    pub reply_timeout_ms: u64,
    #[serde(default = "Config::default_quiet_ms")]
    pub quiet_ms: u64,
    #[serde(default)]
    pub browser: BrowserConfig,
    pub chats: BTreeMap<String, ChatEntry>,
    #[serde(skip)]
    pub file: Option<PathBuf>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BrowserConfig {
    pub command: String,
    pub visible: Option<bool>,
    pub program: Option<PathBuf>,
    pub width: u32,
    pub height: u32,
    pub dark: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    Chromium,
    HeadlessChromium,
    Moli,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Deserialize)]
#[serde(untagged)]
pub enum ChatId {
    Number(i64),
    Name(String),
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum ChatEntry {
    Plain(ChatId),
    Forum { id: ChatId, topics: Vec<i32> },
}

impl Default for BrowserConfig {
    fn default() -> Self {
        Self { command: Self::installed_command(), visible: None, program: None, width: 420, height: 860, dark: false }
    }
}

impl BrowserConfig {
    fn program_name(&self) -> Option<String> {
        Some(self.program.as_ref()?.file_stem()?.to_string_lossy().to_lowercase())
    }

    pub fn engine(&self) -> Engine {
        match self.program_name() {
            Some(name) if name.starts_with("moli") => Engine::Moli,
            Some(name) if name.contains("headless") => Engine::HeadlessChromium,
            _ => Engine::Chromium,
        }
    }

    pub fn has_window(&self) -> bool {
        self.engine() == Engine::Chromium
    }

    pub fn is_visible(&self) -> bool {
        self.visible.unwrap_or(self.has_window())
    }

    pub fn profile_name(&self) -> String {
        self.program_name().map_or("browser".into(), |name| format!("browser-{name}"))
    }

    fn check(&self) -> Result<()> {
        if self.program.as_ref().is_some_and(|program| !program.is_absolute()) {
            return Err(Failure::new("browser.program is not an absolute path", "Use the full path of the browser."));
        }
        if self.program_name().is_some_and(|name| name.contains("firefox")) {
            return Err(Failure::new(
                "Firefox can't keep the Telegram Web login",
                "Use a Chromium browser such as Chrome, Edge or Brave, or Moli.",
            ));
        }
        if self.visible == Some(true) && !self.has_window() {
            return Err(Failure::new("This browser has no window", "Remove `visible = true`."));
        }
        Ok(())
    }

    fn installed_command() -> String {
        if !cfg!(windows) {
            return "agent-browser".into();
        }
        let machine = if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" };
        let program = format!("node_modules/agent-browser/bin/agent-browser-win32-{machine}.exe");
        let folders = std::env::var_os("PATH").unwrap_or_default();
        std::env::split_paths(&folders)
            .filter(|folder| folder.is_absolute())
            .map(|folder| folder.join(&program))
            .find(|program| program.is_file())
            .map_or("agent-browser.cmd".into(), |program| program.to_string_lossy().into_owned())
    }
}

impl Config {
    fn default_reply_timeout_ms() -> u64 {
        8000
    }

    fn default_quiet_ms() -> u64 {
        700
    }

    pub fn default_path() -> Result<PathBuf> {
        let home = std::env::home_dir().filter(|home| home.is_absolute());
        let home = home.ok_or_else(|| Failure::new("The home folder is unknown", "Pass `--config <path>`."))?;
        Ok(home.join(".tgbot-mcp").join("tgbot-mcp.toml"))
    }

    pub async fn load(path: &Path) -> Result<Self> {
        let text = tokio::fs::read_to_string(path).await.map_err(|error| {
            Failure::new(
                format!("Cannot read {}: {error}", path.display()),
                "Copy tgbot-mcp.example.toml to tgbot-mcp.toml and fill it in.",
            )
        })?;
        let config = Self { file: Some(path.into()), ..Self::parse(&text)? };
        if let Some(program) = config.browser.program.as_ref().filter(|program| !program.is_file()) {
            return Err(Failure::new(
                format!("There is no browser at {}", program.display()),
                "Correct `browser.program`, or remove it to use the installed Chrome.",
            ));
        }
        Ok(config)
    }

    pub async fn create_data_dir(&self) -> Result<()> {
        let mut folder = tokio::fs::DirBuilder::new();
        folder.recursive(true);
        #[cfg(unix)]
        folder.mode(0o700);
        let created = folder.create(&self.data_dir).await;
        created.map_err(|error| Failure::new(error, "Check that data_dir can be created."))
    }

    pub fn secrets(&self) -> Vec<PathBuf> {
        self.file.iter().chain([&self.data_dir]).cloned().collect()
    }

    pub fn parse(text: &str) -> Result<Self> {
        let config: Self = toml::from_str(text).map_err(|error| {
            let line = error.span().map_or(0, |span| text[..span.start].lines().count().max(1));
            Failure::new(
                format!("Invalid config near line {line}: {}", error.message()),
                "Compare it with tgbot-mcp.example.toml.",
            )
        })?;
        if config.chats.is_empty() {
            return Err(Failure::new("No chats are configured", "Add at least one entry under [chats]."));
        }
        if !config.data_dir.is_absolute() {
            return Err(Failure::new("data_dir is not an absolute path", "Use a full path outside the repository."));
        }
        config.browser.check()?;
        Ok(config)
    }

    pub fn reply_timeout(&self) -> Duration {
        Duration::from_millis(self.reply_timeout_ms)
    }

    pub fn quiet(&self) -> Duration {
        Duration::from_millis(self.quiet_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_file_is_valid() {
        let config = Config::parse(include_str!("../tgbot-mcp.example.toml"));
        if cfg!(windows) {
            assert_eq!(config.unwrap().chats.len(), 4);
        }
    }

    fn browser(lines: &str) -> Result<BrowserConfig> {
        let root = if cfg!(windows) { "C:" } else { "" };
        let lines = lines.replace("'/", &format!("'{root}/"));
        let head =
            format!("api_id = 1\napi_hash = \"x\"\ndata_dir = '{root}/data'\nchats = {{ private = \"@bot\" }}\n");
        Config::parse(&format!("{head}[browser]\n{lines}")).map(|config| config.browser)
    }

    #[test]
    fn any_browser_can_be_used() {
        for (program, engine, profile) in [
            ("chrome.exe", Engine::Chromium, "browser-chrome"),
            ("msedge.exe", Engine::Chromium, "browser-msedge"),
            ("Brave Browser", Engine::Chromium, "browser-brave browser"),
            ("chromium", Engine::Chromium, "browser-chromium"),
            ("chrome-headless-shell", Engine::HeadlessChromium, "browser-chrome-headless-shell"),
            ("Moli.exe", Engine::Moli, "browser-moli"),
        ] {
            let browser = browser(&format!("program = '/apps/{program}'")).unwrap();
            assert_eq!((browser.engine(), browser.profile_name().as_str()), (engine, profile));
            assert_eq!(browser.is_visible(), engine == Engine::Chromium);
        }
        assert_eq!(browser("").unwrap().profile_name(), "browser");
    }

    #[test]
    fn the_window_can_be_turned_off_but_not_forced() {
        assert!(browser("").unwrap().is_visible());
        assert!(!browser("visible = false").unwrap().is_visible());
        assert!(!browser("visible = false\nprogram = '/apps/chrome'").unwrap().is_visible());
        assert!(browser("visible = true\nprogram = '/apps/moli'").is_err());
    }

    #[test]
    fn unusable_browsers_are_refused() {
        assert!(browser("program = 'chrome'").is_err());
        assert!(browser("program = '/apps/firefox.exe'").is_err());
    }

    #[tokio::test]
    async fn a_missing_browser_is_named() {
        let file = std::env::temp_dir().join(format!("tgbot-mcp-missing-{}.toml", std::process::id()));
        let folder = std::env::temp_dir();
        let text = format!(
            "api_id = 1\napi_hash = \"x\"\ndata_dir = '{0}'\nchats = {{ private = \"@bot\" }}\n[browser]\nprogram = '{1}'\n",
            folder.display(),
            folder.join("no-such-chrome").display()
        );
        std::fs::write(&file, text).unwrap();
        let failure = Config::load(&file).await.unwrap_err().to_string();
        let _ = std::fs::remove_file(&file);
        assert!(failure.contains("no-such-chrome"), "{failure}");
    }

    #[test]
    fn a_broken_file_does_not_reveal_the_secret() {
        let text = "api_id = 1\napi_hash = \"topsecret\n";
        let failure = Config::parse(text).unwrap_err().to_string();
        assert!(failure.contains("line 2") && !failure.contains("topsecret"), "{failure}");
    }

    #[test]
    fn misspelled_key_is_rejected() {
        let text = include_str!("../tgbot-mcp.example.toml").replace("quiet_ms", "quite_ms");
        assert!(Config::parse(&text).is_err());
    }
}
