use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use tgbot_mcp::browser::{Camera, Route, Shot};
use tgbot_mcp::config::{Config, Engine};
use tokio::sync::Mutex;

static SHARED_BROWSER: Mutex<()> = Mutex::const_new(());
const ROUTE: Route = Route { chat_id: 42, topic: None, first_id: 1, message_id: 1 };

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
async fn the_chosen_program_is_started_in_both_modes() {
    let program = std::env::temp_dir().join("my-chrome");
    for visible in [true, false] {
        let workspace = Workspace::new(&format!("program-{visible}"));
        let command = workspace.minimized_browser(false);
        let camera = Camera::new(&workspace.config(&format!(
            "command = '{}'\nvisible = {visible}\nprogram = '{}'",
            command.display(),
            program.display()
        )));
        camera.capture(&ROUTE, Shot::Chat).await.unwrap_err();
        let calls = std::fs::read_to_string(workspace.folder.join("calls")).unwrap().replace('"', "");
        let expected = [format!("--headed {visible}"), format!("--executable-path {}", program.display())];
        assert!(calls.lines().all(|call| expected.iter().all(|part| call.contains(part))), "{calls}");
    }
}

#[tokio::test]
#[ignore = "opens Telegram Web in every browser of TGBOT_MCP_TEST_PROGRAMS"]
async fn every_browser_reports_a_missing_login() {
    let _turn = SHARED_BROWSER.lock().await;
    for (number, program) in programs().iter().enumerate() {
        for hidden in ["", "visible = false\n"] {
            let workspace = Workspace::new(&format!("logged-out-{number}-{}", hidden.len()));
            let config = workspace.config(&format!("{hidden}{program}"));
            let camera = Camera::new(&config);
            let failure = camera.capture(&ROUTE, Shot::Message).await.unwrap_err();
            let agent = in_browser(&config, &["eval", "navigator.userAgent"]);
            camera.close().await;
            assert!(failure.next_step.contains("tgbot-mcp login"), "{program}: {failure}");
            assert!(!config.browser.is_visible() || !agent.contains("Headless"), "{program}: {agent}");
        }
    }
}

#[tokio::test]
#[ignore = "opens Telegram Web in every browser of TGBOT_MCP_TEST_PROGRAMS"]
async fn every_browser_shows_a_login_code_and_blocks_other_sites() {
    let _turn = SHARED_BROWSER.lock().await;
    for (number, program) in programs().iter().enumerate() {
        check_login(&format!("login-{number}"), program).await;
    }
}

#[tokio::test]
#[ignore = "needs Moli in TGBOT_MCP_TEST_PROGRAMS"]
async fn moli_replaces_a_leftover_process_and_stops_cleanly() {
    let _turn = SHARED_BROWSER.lock().await;
    let workspace = Workspace::new("moli-leftover");
    let mut configs = programs().into_iter().map(|program| workspace.config(&program));
    let Some(config) = configs.find(|config| config.browser.engine() == Engine::Moli) else {
        return eprintln!("skipped: Moli is not in TGBOT_MCP_TEST_PROGRAMS");
    };
    let process_file = workspace.folder.join("browser-moli.pid");
    let mut leftover = Command::new(config.browser.program.as_ref().unwrap())
        .args(["serve", "--port", "0", "--profile-dir"])
        .arg(workspace.folder.join("browser-moli"))
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    std::fs::write(&process_file, leftover.id().to_string()).unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    let camera = Camera::new(&config);
    let failure = camera.capture(&ROUTE, Shot::Message).await.unwrap_err();
    let replaced = leftover.try_wait().unwrap().is_some();
    let _ = leftover.kill();
    camera.close().await;
    assert!(failure.next_step.contains("tgbot-mcp login"), "{failure}");
    assert!(replaced && !process_file.exists());
}

#[tokio::test]
#[ignore = "opens Telegram Web"]
async fn the_picture_runs_from_the_command_to_the_reply() {
    let _turn = SHARED_BROWSER.lock().await;
    let workspace = Workspace::new("crop");
    let config = workspace.config("");
    let camera = Camera::new(&config);
    camera.capture(&ROUTE, Shot::Message).await.unwrap_err();
    let page = r#"(() => {
        const bubble = (mid, top, height) => `<div class="bubble" data-mid="${mid}" data-peer-id="42" style="position:absolute;left:8px;width:404px;top:${top}px;height:${height}px">${mid}</div>`;
        document.body.innerHTML = `<div class="chat"><div class="bubbles-viewport" style="position:fixed;top:56px;height:744px;width:404px"></div><div class="scrollable-y" style="position:fixed;inset:0;overflow:auto">${bubble(5, 100, 40)}${bubble(6, 150, 30)}${bubble(7, 200, 90)}${bubble(8, 1000, 900)}<div class="bubbles-corner-button" style="position:fixed;left:380px;top:240px;width:40px;height:40px"></div></div></div>`;
        const shot = { peer: '42', first: '6', last: '7', tallest: 3800, mayGrow: true };
        tgbot.frame(shot);
        const { top, height } = document.getElementById('tgbot-frame').getBoundingClientRect();
        const covered = document.querySelector('.bubbles-corner-button').style.visibility;
        let tall = '';
        try { tgbot.frame({ ...shot, first: '8', last: '8' }) } catch (error) { tall = error.message }
        return [Math.round(top), Math.round(height), covered, tall].join();
    })()"#;
    let seen = in_browser(&config, &["eval", page]);
    camera.close().await;
    let tall = [172, 173].map(|more| format!("147,146,hidden,needs height {};", config.browser.height + more));
    assert!(tall.iter().any(|expected| seen.contains(expected)), "{seen}");
}

fn programs() -> Vec<String> {
    let paths = std::env::var_os("TGBOT_MCP_TEST_PROGRAMS").unwrap_or_default();
    let chosen = std::env::split_paths(&paths).filter(|path| !path.as_os_str().is_empty());
    std::iter::once(String::new()).chain(chosen.map(|path| format!("program = '{}'", path.display()))).collect()
}

fn in_browser(config: &Config, command: &[&str]) -> String {
    let session = if config.browser.engine() == Engine::Moli { "tgbot-mcp-moli" } else { "tgbot-mcp" };
    let headed = config.browser.has_window().to_string();
    let output = Command::new(&config.browser.command)
        .args(["--session", session, "--headed", &headed])
        .args(command)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).into_owned()
}

async fn check_login(name: &str, program: &str) {
    let workspace = Workspace::new(name);
    let config = workspace.config(program);
    let camera = Camera::new(&config);
    let (sender, mut tokens) = tokio::sync::mpsc::unbounded_channel();
    let login = camera.login(1, async |token| {
        sender.send(token).unwrap();
        Ok(())
    });
    let token = tokio::select! {
        token = tokio::time::timeout(Duration::from_secs(40), tokens.recv()) => token.unwrap_or_else(|_| panic!("no login code: {program}")).unwrap(),
        result = login => panic!("{program}: {result:?}"),
    };
    let check = "(async () => { const reach = url => fetch(url, { mode: 'no-cors' }).then(() => 'open', () => 'blocked'); return [await reach('https://example.com/'), await reach('https://1.1.1.1/'), await reach('https://web.telegram.org/k/')].join(); })()";
    let reached = in_browser(&config, &["eval", check]);
    let port = in_browser(&config, &["stream", "status", "--json"]);
    camera.close().await;
    assert!(port.contains("\"enabled\":false"), "{program}: {port}");
    assert!(token.len() >= 32, "{}", token.len());
    assert!(reached.contains("blocked,blocked,open"), "{program}: {reached}");
}
