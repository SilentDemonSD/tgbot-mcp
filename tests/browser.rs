use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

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
        let closed = r#"{"success":false,"error":"Streaming is not enabled for this session"}"#;
        let failed = r#"[{"success":false,"error":"minimized"}]"#;
        let relaunched = format!(r#"[{{"success":{after_relaunch}}}]"#);
        let (name, script) = if cfg!(windows) {
            let script = format!(
                "@echo off\r\necho %*>>\"%~dp0calls\"\r\necho %* | findstr /C:\"stream disable\" >nul && (echo {closed}& exit /b)\r\necho %* | findstr /C:\"--relaunch\" >nul && (echo {relaunched}) || (echo {failed})\r\n"
            );
            ("fake.cmd", script)
        } else {
            let script = format!(
                "#!/bin/sh\ncat >/dev/null\necho \"$*\" >>\"$(dirname \"$0\")/calls\"\ncase \"$*\" in *\"stream disable\"*) echo '{closed}';; *--relaunch*) echo '{relaunched}';; *) echo '{failed}';; esac\n"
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
        assert_eq!(calls.lines().count(), 3, "{calls}");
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
        assert!(failure.next_step.contains("tgbot-mcp login"), "{failure}");
        assert_eq!(agent.contains("Headless"), !visible, "{agent}");
    }
}

#[tokio::test]
#[ignore = "opens Telegram Web in a real browser"]
async fn the_login_code_is_read_and_other_sites_are_blocked() {
    let workspace = Workspace::new("login");
    let programs = std::env::var("TGBOT_MCP_TEST_BROWSER").unwrap_or_default();
    let config = workspace.config(&programs);
    let camera = Camera::new(&config);
    let (sender, mut tokens) = tokio::sync::mpsc::unbounded_channel();
    let login = camera.login(1, async |token| {
        sender.send(token).unwrap();
        Ok(())
    });
    let token = tokio::select! {
        token = tokio::time::timeout(Duration::from_secs(40), tokens.recv()) => token.unwrap().unwrap(),
        result = login => panic!("{result:?}"),
    };
    let check = "(async () => { const reach = url => fetch(url, { mode: 'no-cors' }).then(() => 'open', () => 'blocked'); return [await reach('https://example.com/'), await reach('https://1.1.1.1/'), await reach('https://web.telegram.org/k/')].join(); })()";
    let reached = Command::new(&config.browser.command)
        .args(["--session", "tgbot-mcp", "--headed", "true", "eval", check])
        .output()
        .unwrap();
    let port = Command::new(&config.browser.command)
        .args(["--session", "tgbot-mcp", "--headed", "true", "stream", "status", "--json"])
        .output()
        .unwrap();
    camera.close().await;
    let port = String::from_utf8_lossy(&port.stdout).into_owned();
    assert!(port.contains("\"enabled\":false"), "{port}");
    assert!(token.len() >= 32, "{}", token.len());
    let reached = String::from_utf8_lossy(&reached.stdout).into_owned();
    assert!(reached.contains("blocked,blocked,open"), "{reached}");
}
