use std::collections::HashMap;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{Mutex, OwnedMutexGuard};

use crate::browser::{Camera, Picture, Route, Shot};
use crate::chats::{AllowedChat, ChatRegistry};
use crate::config::Config;
use crate::error::{Failure, Result};
use crate::screen::{ChangeKind, PressOutcome, Screen};
use crate::telegram::{ButtonChoice, Observation, Outgoing, Place, Telegram};

const AFTER_POPUP: Duration = Duration::from_millis(1500);
const MAX_MESSAGES: usize = 50;

type Turn = Arc<Mutex<()>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PictureMode {
    Message,
    Chat,
    None,
}

#[derive(Debug, Clone)]
pub struct View {
    pub screen: Screen,
    pub picture: Option<Picture>,
}

pub struct Tester {
    chats: ChatRegistry,
    telegram: Telegram,
    camera: Camera,
    upload_dirs: Vec<PathBuf>,
    secrets: Vec<PathBuf>,
    reply_timeout: Duration,
    quiet: Duration,
    turns: Mutex<HashMap<(i64, Option<i32>), Turn>>,
}

impl Tester {
    pub async fn connect(config: &Config) -> Result<Self> {
        Ok(Self::assemble(config, Telegram::connect(config).await?))
    }

    pub(crate) fn assemble(config: &Config, telegram: Telegram) -> Self {
        Self {
            chats: ChatRegistry::new(config.chats.clone()),
            telegram,
            camera: Camera::new(config),
            upload_dirs: config.upload_dirs.clone(),
            secrets: config.secrets(),
            reply_timeout: config.reply_timeout(),
            quiet: config.quiet(),
            turns: Mutex::default(),
        }
    }

    pub fn chats(&self) -> Vec<AllowedChat> {
        self.chats.all()
    }

    pub async fn look(
        &self,
        alias: &str,
        topic: Option<i32>,
        message_id: Option<i32>,
        limit: usize,
        mode: PictureMode,
    ) -> Result<View> {
        let chat = self.chats.resolve(alias, topic)?;
        let place = self.telegram.place(&chat).await?;
        let messages = match message_id {
            Some(id) => self.telegram.messages(place, &[id]).await?,
            None => self.telegram.recent(place, limit.clamp(1, MAX_MESSAGES)).await?,
        };
        if let (Some(id), true) = (message_id, messages.is_empty()) {
            return Err(Failure::new(format!("Message {id} is not in this chat"), "Call tg_look without message_id."));
        }
        let target = messages.last().map(|message| (message.id, message.id));
        let screen = Screen {
            chat: chat.alias,
            topic,
            press: None,
            changes: Vec::new(),
            timed_out: false,
            messages,
            picture_error: None,
        };
        Ok(self.with_picture(screen, place, target, mode).await)
    }

    pub async fn send(&self, alias: &str, topic: Option<i32>, outgoing: Outgoing, mode: PictureMode) -> Result<View> {
        if outgoing.file.is_none() && outgoing.text.as_ref().is_none_or(|text| text.trim().is_empty()) {
            return Err(Failure::new("Nothing to send", "Set `text`, `file` or both."));
        }
        let chat = self.chats.resolve(alias, topic)?;
        let place = self.telegram.place(&chat).await?;
        let _turn = self.turn(place).await;
        let file = match &outgoing.file {
            Some(path) => Some(self.allowed_file(path).await?),
            None => None,
        };
        let watcher = self.telegram.watch(place);
        let sent = self.telegram.send(place, &Outgoing { file, ..outgoing }).await?;
        let (seen, ()) = tokio::join!(
            watcher.after(sent).settle(self.reply_timeout, self.quiet),
            self.prepare_picture(place, sent, mode)
        );
        self.after_action(chat, place, None, seen, sent, mode).await
    }

    pub async fn press(
        &self,
        alias: &str,
        topic: Option<i32>,
        message_id: i32,
        choice: ButtonChoice,
        mode: PictureMode,
    ) -> Result<View> {
        let chat = self.chats.resolve(alias, topic)?;
        let place = self.telegram.place(&chat).await?;
        let _turn = self.turn(place).await;
        let (outcome, watcher) = self.telegram.press(place, message_id, &choice).await?;
        let seen = match Self::wait_after(&outcome, self.reply_timeout) {
            Some(limit) => {
                tokio::join!(watcher.settle(limit, self.quiet), self.prepare_picture(place, message_id, mode)).0
            }
            None => Observation { changes: Vec::new(), timed_out: false },
        };
        self.after_action(chat, place, Some(outcome), seen, message_id, mode).await
    }

    async fn prepare_picture(&self, place: Place, message_id: i32, mode: PictureMode) {
        if mode != PictureMode::None {
            self.camera.prepare(&Self::route(place, message_id, message_id)).await;
        }
    }

    fn route(place: Place, first_id: i32, message_id: i32) -> Route {
        Route { chat_id: place.chat_id, topic: place.topic, first_id, message_id }
    }

    async fn turn(&self, place: Place) -> OwnedMutexGuard<()> {
        let turn = self.turns.lock().await.entry((place.chat_id, place.topic)).or_default().clone();
        turn.lock_owned().await
    }

    fn wait_after(outcome: &PressOutcome, limit: Duration) -> Option<Duration> {
        match outcome {
            PressOutcome::Answer { text: Some(_), .. } | PressOutcome::Answer { url: Some(_), .. } => {
                Some(limit.min(AFTER_POPUP))
            }
            PressOutcome::Answer { .. } | PressOutcome::SentText { .. } => Some(limit),
            PressOutcome::NoAnswer => Some(limit.min(AFTER_POPUP)),
            _ => None,
        }
    }

    async fn after_action(
        &self,
        chat: AllowedChat,
        place: Place,
        press: Option<PressOutcome>,
        seen: Observation,
        acted_on: i32,
        mode: PictureMode,
    ) -> Result<View> {
        let mut ids: Vec<i32> = seen
            .changes
            .iter()
            .filter(|change| change.kind != ChangeKind::Deleted)
            .map(|change| change.message_id)
            .collect();
        if ids.is_empty() {
            ids.push(acted_on);
        }
        let messages = self.telegram.messages(place, &ids).await.map_err(|failure| {
            Failure::new(
                format!("The action was done, but its result could not be read: {}", failure.problem),
                "Do not repeat the action. Call tg_look to see the chat.",
            )
        })?;
        let shown = messages.iter().map(|message| message.id);
        let first = if press.is_none() { Some(acted_on) } else { shown.clone().min() };
        let target = first.zip(shown.max());
        let screen = Screen {
            chat: chat.alias,
            topic: chat.topic,
            press,
            changes: seen.changes,
            timed_out: seen.timed_out,
            messages,
            picture_error: None,
        };
        Ok(self.with_picture(screen, place, target, mode).await)
    }

    async fn with_picture(
        &self,
        mut screen: Screen,
        place: Place,
        target: Option<(i32, i32)>,
        mode: PictureMode,
    ) -> View {
        let shot = match mode {
            PictureMode::Message => Shot::Message,
            PictureMode::Chat => Shot::Chat,
            PictureMode::None => {
                return View { screen, picture: None };
            }
        };
        let Some((first_id, message_id)) = target else {
            screen.picture_error = Some("There is no message to show.".into());
            return View { screen, picture: None };
        };
        match self.camera.capture(&Self::route(place, first_id, message_id), shot).await {
            Ok(picture) => View { screen, picture: Some(picture) },
            Err(failure) => {
                screen.picture_error = Some(failure.to_string());
                View { screen, picture: None }
            }
        }
    }

    async fn allowed_file(&self, path: &Path) -> Result<PathBuf> {
        Self::check_file(path, &self.upload_dirs, &self.secrets).await
    }

    async fn check_file(path: &Path, folders: &[PathBuf], secrets: &[PathBuf]) -> Result<PathBuf> {
        let refused = || {
            Failure::new(
                format!("{} is missing or outside the allowed upload folders", path.display()),
                "Check the path, or ask the user to add its folder to upload_dirs.",
            )
        };
        if !Self::is_local(path) {
            return Err(refused());
        }
        let real = tokio::fs::canonicalize(path).await.map_err(|_| refused())?;
        if Self::is_inside(&real, secrets).await {
            return Err(Failure::new(
                format!("{} holds the account login", path.display()),
                "This file can never be uploaded.",
            ));
        }
        if Self::is_inside(&real, folders).await {
            return Ok(real);
        }
        Err(refused())
    }

    fn is_local(path: &Path) -> bool {
        let on_disk = match path.components().next() {
            Some(Component::Prefix(prefix)) => matches!(prefix.kind(), Prefix::Disk(_)),
            _ => true,
        };
        on_disk && !(cfg!(windows) && path.to_string_lossy().contains('?'))
    }

    async fn is_inside(real: &Path, places: &[PathBuf]) -> bool {
        for place in places {
            if tokio::fs::canonicalize(place).await.is_ok_and(|place| real.starts_with(place)) {
                return true;
            }
        }
        false
    }

    pub async fn close(&self) {
        tokio::join!(self.telegram.close(), self.camera.close());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vaegram::test::{TestMessage, TestUser};

    impl Tester {
        fn offline(client: vaegram::Client) -> Self {
            let config = Config::parse(&format!(
                "api_id = 1\napi_hash = 'x'\ndata_dir = '{}'\n[chats]\nprivate = 42\n",
                std::env::temp_dir().display()
            ))
            .unwrap();
            Self::assemble(&config, Telegram::attach(client))
        }
    }

    #[tokio::test]
    async fn files_outside_upload_dirs_are_refused() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let (inside, outside) = (root.join("src/lib.rs"), root.join("Cargo.toml"));
        let folders = [root.join("src")];
        assert!(Tester::check_file(&inside, &folders, &[]).await.is_ok());
        assert!(Tester::check_file(&outside, &folders, &[]).await.is_err());
        assert!(Tester::check_file(&root.join("src/../Cargo.toml"), &folders, &[]).await.is_err());
        assert!(Tester::check_file(&inside, &[], &[]).await.is_err());
    }

    #[tokio::test]
    async fn the_login_is_never_uploaded_even_from_an_allowed_folder() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let secrets = [root.join("Cargo.toml"), root.join("src")];
        for secret in ["Cargo.toml", "src/lib.rs", "docs/../src/lib.rs"] {
            let failure =
                Tester::check_file(&root.join(secret), std::slice::from_ref(&root), &secrets).await.unwrap_err();
            assert!(failure.problem.contains("holds the account login"), "{failure}");
        }
        assert!(Tester::check_file(&root.join("LICENSE"), std::slice::from_ref(&root), &secrets).await.is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn network_and_device_paths_are_refused_before_they_are_opened() {
        let paths =
            [r"\\host\share\x", "//host/share/x", r"\\?\UNC\host\share\x", r"\??\UNC\host\share\x", r"\\.\pipe\x"];
        for path in paths {
            assert!(!Tester::is_local(Path::new(path)), "{path}");
        }
        for path in [r"C:\reports\x.png", "reports/x.png"] {
            assert!(Tester::is_local(Path::new(path)), "{path}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn actions_in_one_chat_do_not_see_each_others_replies() {
        let (client, recorder) = vaegram::Client::recording();
        recorder.know_user(TestUser::new(42));
        let tester = Tester::offline(client);
        let send = |text: &str| {
            let outgoing = Outgoing { text: Some(text.into()), ..Outgoing::default() };
            tester.send("private", None, outgoing, PictureMode::None)
        };
        let bot = async {
            for reply in [501, 502] {
                while recorder.recv().await.unwrap().method != "messages.sendMessage" {}
                recorder.feed(TestMessage::private(42, "reply").id(reply)).await;
            }
        };
        let _ = tokio::join!(send("first"), send("second"), bot);
        let order: Vec<_> =
            recorder.calls().iter().map(|call| call.method).filter(|name| *name != "users.getUsers").collect();
        assert_eq!(order, ["messages.sendMessage", "messages.getMessages"].repeat(2));
    }

    #[tokio::test(start_paused = true)]
    async fn an_unreadable_result_does_not_invite_a_second_send() {
        let (client, recorder) = vaegram::Client::recording();
        recorder.know_user(TestUser::new(42));
        let outgoing = Outgoing { text: Some("/pay".into()), ..Outgoing::default() };
        let failure = Tester::offline(client).send("private", None, outgoing, PictureMode::None).await.unwrap_err();
        assert_eq!(recorder.sent_texts(42), ["/pay"]);
        assert!(failure.next_step.contains("Do not repeat"));
    }

    #[test]
    fn an_unconfirmed_send_does_not_invite_a_second_one() {
        for error in [vaegram::Error::Timeout, vaegram::Error::Disconnected] {
            let failure = Failure::of_action(error);
            assert!(failure.next_step.contains("Do not repeat"), "{failure}");
        }
        let refused = vaegram::Error::Rpc(vaegram::RpcError::new(403, "CHAT_WRITE_FORBIDDEN", None));
        assert!(!Failure::of_action(refused).next_step.contains("Do not repeat"));
    }

    #[test]
    fn links_do_not_wait_for_the_bot() {
        let limit = Duration::from_secs(8);
        assert_eq!(Tester::wait_after(&PressOutcome::Url { url: String::new() }, limit), None);
        let silent = PressOutcome::Answer { text: None, alert: false, url: None };
        assert_eq!(Tester::wait_after(&silent, limit), Some(limit));
    }
}
