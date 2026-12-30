use tgbot_mcp::browser::{Camera, Route, Shot};
use tgbot_mcp::config::Config;

#[tokio::test]
#[ignore = "opens Telegram Web in a real browser"]
async fn a_logged_out_browser_is_reported() {
    let folder = std::env::temp_dir().join(format!("tgbot-mcp-browser-{}", std::process::id()));
    let text =
        format!("api_id = 1\napi_hash = \"x\"\ndata_dir = '{}'\n[chats]\nprivate = \"@bot\"\n", folder.display());
    let camera = Camera::new(&Config::parse(&text).unwrap());
    let route = Route { chat_id: 42, topic: None, message_id: 1 };
    let failure = camera.capture(&route, Shot::Message).await.unwrap_err();
    camera.close().await;
    let _ = tokio::fs::remove_dir_all(&folder).await;
    assert!(failure.next_step.contains("login-web"), "{failure}");
}
