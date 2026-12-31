use std::path::{Path, PathBuf};
use std::process::Command;

use tgbot_mcp::browser::{Camera, Route, Shot};
use tgbot_mcp::config::Config;

const ROUTE: Route = Route { chat_id: 42, topic: None, message_id: 1 };

struct Workspace {
    folder: PathBuf,
}

impl Workspace {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("tgbot-mcp-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        Self { folder }
    }

    fn config(&self, browser: &str) -> Config {
        let folder = self.folder.display();
        Config::parse(&format!(
            "api_id = 1\napi_hash = \"x\"\ndata_dir = '{folder}'\n[browser]\n{browser}\n[chats]\nprivate = \"@bot\"\n"
        ))
        .unwrap()
    }

    fn minimized_browser(&self, after_relaunch: bool) -> PathBuf {
        let failed = r#"[{"success":false,"error":"minimized"}]"#;
        let relaunched = format!(r#"[{{"success":{after_relaunch}}}]"#);
        let (name, script) = if cfg!(windows) {
            let script = format!(
                "@echo off\r\necho %*>>\"%~dp0calls\"\r\necho %* | findstr /C:\"--relaunch\" >nul && (echo {relaunched}) || (echo {failed})\r\n"
            );
            ("fake.cmd", script)
        } else {
            let script = format!(
                "#!/bin/sh\ncat >/dev/null\necho \"$*\" >>\"$(dirname \"$0\")/calls\"\ncase \"$*\" in *--relaunch*) echo '{relaunched}';; *) echo '{failed}';; esac\n"
            );
            ("fake.sh", script)
        };
        let path = self.folder.join(name);
        std::fs::write(&path, script).unwrap();
        Self::make_executable(&path);
        path
    }

    #[cfg(unix)]
    fn make_executable(path: &Path) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[cfg(not(unix))]
    fn make_executable(_: &Path) {}
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

#[tokio::test]
async fn a_stuck_window_is_relaunched_only_once() {
    for recovers in [true, false] {
        let workspace = Workspace::new(&format!("stuck-{recovers}"));
        std::fs::write(workspace.folder.join("picture.png"), "png").unwrap();
        let command = workspace.minimized_browser(recovers);
        let camera = Camera::new(&workspace.config(&format!("command = '{}'", command.display())));
        assert_eq!(camera.capture(&ROUTE, Shot::Chat).await.is_ok(), recovers);
        let calls = std::fs::read_to_string(workspace.folder.join("calls")).unwrap();
        assert_eq!(calls.lines().count(), 2, "{calls}");
    }
}

#[tokio::test]
async fn each_mode_starts_its_own_program() {
    for (visible, program) in [(true, "my-chrome"), (false, "my-shell")] {
        let workspace = Workspace::new(&format!("program-{visible}"));
        let command = workspace.minimized_browser(false);
        let camera = Camera::new(&workspace.config(&format!(
            "command = '{}'\nvisible = {visible}\nchrome = 'my-chrome'\nheadless_shell = 'my-shell'",
            command.display()
        )));
        camera.capture(&ROUTE, Shot::Chat).await.unwrap_err();
        let calls = std::fs::read_to_string(workspace.folder.join("calls")).unwrap();
        assert!(calls.lines().all(|call| call.contains(&format!("--executable-path {program}"))), "{calls}");
    }
}

#[tokio::test]
#[ignore = "opens Telegram Web in a real browser"]
async fn a_logged_out_browser_is_reported_in_both_modes() {
    let workspace = Workspace::new("browser");
    let programs = std::env::var("TGBOT_MCP_TEST_BROWSER").unwrap_or_default();
    for visible in [true, false] {
        let config = workspace.config(&format!("visible = {visible}\n{programs}"));
        let camera = Camera::new(&config);
        let failure = camera.capture(&ROUTE, Shot::Message).await.unwrap_err();
        let agent = Command::new(&config.browser.command)
            .args(["--session", "tgbot-mcp", "--headed", &visible.to_string(), "eval", "navigator.userAgent"])
            .output()
            .unwrap();
        let agent = String::from_utf8_lossy(&agent.stdout).into_owned();
        if !visible {
            camera.close().await;
        }
        assert!(failure.next_step.contains("login-web"), "{failure}");
        assert_eq!(agent.contains("Headless"), !visible, "{agent}");
    }
}
