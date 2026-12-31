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
    pub visible: bool,
    pub chrome: Option<PathBuf>,
    pub headless_shell: Option<PathBuf>,
    pub width: u32,
    pub height: u32,
    pub dark: bool,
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
        Self {
            command: Self::installed_command(),
            visible: true,
            chrome: None,
            headless_shell: None,
            width: 420,
            height: 860,
            dark: false,
        }
    }
}

impl BrowserConfig {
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
        Ok(Self { file: Some(path.into()), ..Self::parse(&text)? })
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
        if config.browser.headless_shell.is_some() && config.browser.chrome.is_none() {
            return Err(Failure::new(
                "headless_shell is set without chrome",
                "Set `chrome` to a Chrome of the same version, or the saved login can be lost.",
            ));
        }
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

    #[test]
    fn browser_is_visible_unless_turned_off() {
        let shown = "api_id = 1\napi_hash = \"x\"\ndata_dir = '/data'\nchats = { private = \"@bot\" }\n[browser]\n";
        let shown = shown.replace("/data", if cfg!(windows) { "C:/data" } else { "/data" });
        assert!(Config::parse(&shown).unwrap().browser.visible);
        assert!(!Config::parse(&format!("{shown}visible = false")).unwrap().browser.visible);
    }

    #[test]
    fn headless_shell_needs_its_matching_chrome() {
        let folder = if cfg!(windows) { "C:/data" } else { "/data" };
        let text = format!(
            "api_id = 1\napi_hash = \"x\"\ndata_dir = '{folder}'\nchats = {{ private = \"@bot\" }}\n[browser]\nheadless_shell = 'shell'\n"
        );
        assert!(Config::parse(&text).is_err());
        assert!(Config::parse(&format!("{text}chrome = 'chrome'")).is_ok());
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
