mod mapping;
mod rich;
mod watcher;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::Notify;
use vaegram::filters;
use vaegram::raw::functions::auth::AcceptLoginToken;
use vaegram::types::{ButtonRef, ClickResult, LinkPreviewOptions, Message, ReplyMarkup, Text};
use vaegram::{Client, ClientBuilder};

use crate::chats::AllowedChat;
use crate::config::{ChatId, Config};
use crate::error::{Failure, Result};
use crate::pacer::{Action, LONGEST_SILENT_WAIT, Pacer};
use crate::screen::{Change, ChangeKind, MessageView, PressOutcome};

pub use mapping::MessageMapper;
use watcher::Updates;
pub use watcher::{Observation, Watcher};

const GENERAL_TOPIC: i32 = 1;
const LOGIN_CODES_CHAT: i64 = 777_000;
const PEER_LOOKUP_DIALOGS: usize = 200;
const RESTART_DELAY: Duration = Duration::from_secs(5);
const START_LIMIT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub chat_id: i64,
    pub topic: Option<i32>,
}

#[derive(Debug, Clone)]
pub enum ButtonChoice {
    Text(String),
    Position(usize, usize),
}

#[derive(Debug, Clone, Default)]
pub struct Outgoing {
    pub text: Option<String>,
    pub file: Option<PathBuf>,
    pub reply_to: Option<i32>,
}

pub struct Telegram {
    client: Client,
    updates: Arc<Updates>,
    chat_ids: Mutex<HashMap<ChatId, i64>>,
    pacer: Pacer,
}

impl Telegram {
    fn builder(config: &Config) -> ClientBuilder {
        Client::builder("account", config.api_id, config.api_hash.clone())
            .workdir(&config.data_dir)
            .catch_up(false)
            .flood_sleep_threshold(LONGEST_SILENT_WAIT)
            .max_flood_sleeps(1)
    }

    pub async fn login(config: &Config) -> Result<Self> {
        config.create_data_dir().await?;
        Ok(Self::attach(Self::builder(config).start().await?))
    }

    pub async fn account(&self) -> Result<(i64, String)> {
        let user = self.client.get_me().await?;
        Ok((user.id, user.full_name()))
    }

    pub async fn approve_web_login(&self, token: Vec<u8>) -> Result<()> {
        self.client.invoke(&AcceptLoginToken { token }).await?;
        Ok(())
    }

    pub async fn connect(config: &Config) -> Result<Self> {
        let not_logged_in =
            || Failure::new("The Telegram account is not logged in", "Ask the user to run `tgbot-mcp login`.");
        if !config.data_dir.is_dir() {
            return Err(not_logged_in());
        }
        let client = Self::builder(config).connect().await?;
        if !client.is_authorized().await? {
            client.close().await;
            return Err(not_logged_in());
        }
        let telegram = Self::attach(client);
        telegram.receive_updates().await?;
        Ok(telegram)
    }

    async fn receive_updates(&self) -> Result<()> {
        let ready = Arc::new(Notify::new());
        let started = ready.clone();
        self.client.on_start(move |_| {
            started.notify_one();
            async { Ok(()) }
        });
        tokio::spawn(Self::listen(self.client.clone()));
        if tokio::time::timeout(START_LIMIT, ready.notified()).await.is_err() {
            self.client.close().await;
            return Err(Failure::new("Telegram updates did not start in time", "Check the connection, then retry."));
        }
        Ok(())
    }

    async fn listen(client: Client) {
        while let Err(error) = client.run().await {
            eprintln!("telegram updates stopped: {error}");
            if matches!(error, vaegram::Error::Disconnected) {
                break;
            }
            tokio::time::sleep(RESTART_DELAY).await;
        }
    }

    pub fn attach(client: Client) -> Self {
        let updates = Arc::new(Updates::default());
        let deletions = updates.clone();
        client.on_deleted_messages(filters::all(), move |deleted| {
            deletions.delete(deleted.chat.map(|chat| chat.id), &deleted.message_ids);
            async { Ok(()) }
        });
        Self { client, updates, chat_ids: Mutex::default(), pacer: Pacer::default() }
    }

    fn follow(&self, chat_id: i64) {
        let updates = self.updates.clone();
        self.client.on_message(filters::chat(chat_id), move |message| {
            let place = Self::place_of(&message);
            updates.remember(place, message.id);
            if !message.outgoing {
                updates.publish(place, Change { kind: ChangeKind::New, message_id: message.id });
            }
            async { Ok(()) }
        });
        let updates = self.updates.clone();
        self.client.on_edited_message(filters::chat(chat_id), move |message| {
            let place = Self::place_of(&message);
            updates.remember(place, message.id);
            updates.publish(place, Change { kind: ChangeKind::Edited, message_id: message.id });
            async { Ok(()) }
        });
    }

    fn place_of(message: &Message) -> Place {
        let topic = match (message.chat.is_forum, message.is_topic_message) {
            (_, true) => message.message_thread_id,
            (true, false) => Some(GENERAL_TOPIC),
            (false, false) => None,
        };
        Place { chat_id: message.chat.id, topic }
    }

    pub async fn place(&self, chat: &AllowedChat) -> Result<Place> {
        let known = self.chat_ids.lock().unwrap_or_else(PoisonError::into_inner).get(&chat.id).copied();
        let chat_id = match known {
            Some(id) => id,
            None => {
                let id = self.find_chat(&chat.id).await?;
                if id == LOGIN_CODES_CHAT {
                    return Err(Failure::new(
                        "This chat receives Telegram login codes, so it can't be used",
                        "Ask the user to remove it from the config.",
                    ));
                }
                let mut chat_ids = self.chat_ids.lock().unwrap_or_else(PoisonError::into_inner);
                if chat_ids.insert(chat.id.clone(), id).is_none() {
                    self.follow(id);
                }
                id
            }
        };
        Ok(Place { chat_id, topic: chat.topic })
    }

    async fn find_chat(&self, id: &ChatId) -> Result<i64> {
        match id {
            ChatId::Name(name) => Ok(self.client.resolve_username(name.trim_start_matches('@')).await?),
            ChatId::Number(id) => {
                if self.client.resolve_peer(*id).await.is_err() {
                    self.client.get_dialogs().limit(PEER_LOOKUP_DIALOGS).await?;
                    self.client.resolve_peer(*id).await?;
                }
                Ok(*id)
            }
        }
    }

    pub fn watch(&self, place: Place) -> Watcher {
        self.updates.watch(place)
    }

    pub async fn recent(&self, place: Place, limit: usize) -> Result<Vec<MessageView>> {
        let mut messages = match place.topic {
            Some(topic) => self.client.get_discussion_replies(place.chat_id, topic).limit(limit).await?,
            None => self.client.get_chat_history(place.chat_id).limit(limit).await?,
        };
        messages.reverse();
        self.describe(place, messages).await
    }

    pub async fn messages(&self, place: Place, ids: &[i32]) -> Result<Vec<MessageView>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut messages = Vec::with_capacity(ids.len());
        for (id, found) in ids.iter().zip(self.client.get_messages(place.chat_id, ids).await?) {
            messages.extend(match found {
                Some(message) => Some(message),
                None => self.service_message(place.chat_id, *id).await?,
            });
        }
        self.describe(place, messages).await
    }

    async fn service_message(&self, chat_id: i64, id: i32) -> Result<Option<Message>> {
        let nearest = self.client.get_chat_history(chat_id).offset_id(id.saturating_add(1)).limit(1).await?;
        Ok(nearest.into_iter().find(|message| message.id == id))
    }

    async fn describe(&self, place: Place, messages: Vec<Message>) -> Result<Vec<MessageView>> {
        let mut views = Vec::with_capacity(messages.len());
        for message in messages.into_iter().filter(|message| Self::belongs(message, place)) {
            self.updates.remember(Self::place_of(&message), message.id);
            let partial = message.rich_message.as_ref().is_some_and(|rich| rich.is_partial);
            let full = if partial { self.client.get_rich_message(place.chat_id, message.id).await? } else { None };
            views.push(MessageMapper::view(full.as_ref().unwrap_or(&message)));
        }
        Ok(views)
    }

    fn belongs(message: &Message, place: Place) -> bool {
        message.chat.id == place.chat_id
            && (place.topic.is_none()
                || Self::place_of(message).topic == place.topic
                || Some(message.id) == place.topic)
    }

    async fn message(&self, place: Place, message_id: i32) -> Result<Message> {
        self.client
            .get_messages(place.chat_id, &[message_id])
            .await?
            .into_iter()
            .flatten()
            .find(|message| Self::belongs(message, place))
            .ok_or_else(|| {
                Failure::new(
                    format!("Message {message_id} is not in this chat"),
                    "Call tg_look to list current messages.",
                )
            })
    }

    pub async fn send(&self, place: Place, outgoing: &Outgoing) -> Result<i32> {
        if let Some(id) = outgoing.reply_to {
            self.message(place, id).await?;
        }
        self.pacer.turn(Action::Message { chat_id: place.chat_id }).await?;
        let sent = match self.deliver(place, outgoing).await {
            Ok(sent) => sent,
            Err(error) => {
                self.pacer.learn(&error).await;
                return Err(Failure::of_action(error));
            }
        };
        self.updates.remember(place, sent.id);
        Ok(sent.id)
    }

    async fn deliver(&self, place: Place, outgoing: &Outgoing) -> vaegram::Result<Message> {
        let text = Text::new().plain(outgoing.text.clone().unwrap_or_default());
        let topic = place.topic.unwrap_or(GENERAL_TOPIC);
        let mut no_preview = LinkPreviewOptions::default();
        no_preview.is_disabled = true;
        Ok(match &outgoing.file {
            None => {
                let request = self
                    .client
                    .send_message(place.chat_id, text)
                    .message_thread_id(topic)
                    .link_preview_options(no_preview);
                match outgoing.reply_to {
                    Some(id) => request.reply_to(id).await?,
                    None => request.await?,
                }
            }
            Some(path) if Self::is_photo(path) => {
                let request = self.client.send_photo(place.chat_id, path).caption(text).message_thread_id(topic);
                match outgoing.reply_to {
                    Some(id) => request.reply_to(id).await?,
                    None => request.await?,
                }
            }
            Some(path) => {
                let request = self.client.send_document(place.chat_id, path).caption(text).message_thread_id(topic);
                match outgoing.reply_to {
                    Some(id) => request.reply_to(id).await?,
                    None => request.await?,
                }
            }
        })
    }

    fn is_photo(path: &Path) -> bool {
        path.extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| ["jpg", "jpeg", "png", "webp"].contains(&extension.to_ascii_lowercase().as_str()))
    }

    pub async fn press(&self, place: Place, message_id: i32, choice: &ButtonChoice) -> Result<(PressOutcome, Watcher)> {
        let message = self.message(place, message_id).await?;
        let button = match choice {
            ButtonChoice::Text(text) => ButtonRef::Text(text),
            ButtonChoice::Position(row, column) => ButtonRef::Position(*row, *column),
        };
        let view = MessageMapper::view(&message);
        if !MessageMapper::has_button(&view, choice) {
            return Err(Failure::new(
                format!("Message {message_id} has no such button"),
                format!("Buttons on it: {}.", view.button_names()),
            ));
        }
        let asks_bot = matches!(message.reply_markup(), Some(ReplyMarkup::Inline(_)));
        self.pacer.turn(if asks_bot { Action::Press } else { Action::Message { chat_id: place.chat_id } }).await?;
        let watcher = self.watch(place);
        let outcome = match message.click(button).await {
            Ok(ClickResult::Answer(answer)) => {
                PressOutcome::Answer { text: answer.text, alert: answer.is_alert, url: answer.url }
            }
            Ok(ClickResult::Sent(sent)) => {
                self.updates.remember(place, sent.id);
                PressOutcome::SentText { message_id: sent.id }
            }
            Ok(ClickResult::Url(url)) => PressOutcome::Url { url },
            Ok(ClickResult::SwitchInline { query, is_same_chat, .. }) => {
                PressOutcome::SwitchInline { query, same_chat: is_same_chat }
            }
            Ok(ClickResult::Copy(text)) => PressOutcome::Copy { text },
            Ok(ClickResult::User(user_id)) => PressOutcome::Profile { user_id },
            Ok(_) => {
                return Err(Failure::new("This button type is not supported yet", "Report it as a bug."));
            }
            Err(error) if error.is("BOT_RESPONSE_TIMEOUT") || asks_bot && matches!(error, vaegram::Error::Timeout) => {
                PressOutcome::NoAnswer
            }
            Err(vaegram::Error::InvalidArgument(reason)) => {
                return Err(Failure::new(reason, "This button needs a person or the official app."));
            }
            Err(error) => {
                self.pacer.learn(&error).await;
                return Err(Failure::of_action(error));
            }
        };
        Ok((outcome, watcher))
    }

    pub async fn close(&self) {
        self.client.close().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vaegram::Error;
    use vaegram::test::{CallKind, Reply, TestBuilder, TestChat, TestMessage, TestUser};

    const FORUM: i64 = -1_001_234_567_890;

    #[tokio::test(start_paused = true)]
    async fn a_reply_in_the_watched_topic_is_observed_and_others_are_not() {
        let (client, recorder) = Client::recording();
        let telegram = Telegram::attach(client);
        let watcher = telegram.watch(followed(&telegram, FORUM, Some(12)).await);
        let forum = || TestChat::supergroup(FORUM).forum(true);
        recorder.feed(TestMessage::in_chat(forum(), TestUser::new(7), "other").id(1).thread_id(15)).await;
        recorder.feed(TestMessage::in_chat(forum(), TestUser::new(7), "mine").id(2).thread_id(12)).await;
        recorder.feed(TestMessage::private(7, "private").id(3)).await;
        let seen = watcher.settle(LIMIT, QUIET).await;
        assert_eq!(seen.changes.iter().map(|change| change.message_id).collect::<Vec<_>>(), [2]);
    }

    #[tokio::test]
    async fn text_is_sent_literally_into_the_topic() {
        let (client, recorder) = Client::recording();
        let telegram = Telegram::attach(client);
        let outgoing = Outgoing { text: Some("/start <b>x</b>".into()), ..Outgoing::default() };
        telegram.send(Place { chat_id: 42, topic: None }, &outgoing).await.unwrap();
        assert_eq!(recorder.sent_texts(42), ["/start <b>x</b>"]);
    }

    const LIMIT: Duration = Duration::from_secs(8);
    const QUIET: Duration = Duration::from_millis(700);

    async fn followed(telegram: &Telegram, id: i64, topic: Option<i32>) -> Place {
        telegram.place(&AllowedChat { alias: "chat".into(), id: ChatId::Number(id), topic }).await.unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn the_accounts_own_message_does_not_end_the_wait() {
        let (client, recorder) = Client::recording();
        let telegram = Telegram::attach(client);
        let watcher = telegram.watch(followed(&telegram, 7, None).await);
        recorder.feed(TestMessage::private(7, "/start").id(1).outgoing(true)).await;
        let (seen, ()) = tokio::join!(watcher.settle(LIMIT, QUIET), async {
            tokio::time::sleep(Duration::from_secs(3)).await;
            recorder.feed(TestMessage::private(7, "Welcome").id(2)).await;
        });
        assert_eq!(seen.changes, [Change { kind: ChangeKind::New, message_id: 2 }]);
        assert!(!seen.timed_out);
    }

    #[tokio::test(start_paused = true)]
    async fn a_chat_without_a_configured_topic_hears_every_topic() {
        let (client, recorder) = Client::recording();
        let telegram = Telegram::attach(client);
        let watcher = telegram.watch(followed(&telegram, 7, None).await);
        recorder.feed(TestMessage::private(7, "in a thread").id(2).thread_id(5)).await;
        assert_eq!(watcher.settle(LIMIT, QUIET).await.changes, [Change { kind: ChangeKind::New, message_id: 2 }]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_burst_before_settling_loses_nothing() {
        let (client, recorder) = Client::recording();
        let telegram = Telegram::attach(client);
        let watcher = telegram.watch(followed(&telegram, 7, None).await);
        for id in 1..=300 {
            recorder.feed(TestMessage::private(7, "tick").id(id)).await;
        }
        assert_eq!(watcher.settle(LIMIT, QUIET).await.changes.len(), 300);
    }

    #[tokio::test(start_paused = true)]
    async fn deletions_reach_only_the_topic_they_belong_to() {
        let (client, recorder) = Client::recording();
        let telegram = Telegram::attach(client);
        let place = followed(&telegram, FORUM, Some(12)).await;
        let (topic, whole_chat) = (telegram.watch(place), telegram.watch(Place { topic: None, ..place }));
        let message = |id, topic| {
            TestMessage::in_chat(TestChat::supergroup(FORUM).forum(true), TestUser::new(7), "x")
                .id(id)
                .thread_id(topic)
                .outgoing(true)
        };
        recorder.feed(message(1, 12)).await;
        recorder.feed(message(2, 15)).await;
        telegram.updates.delete(Some(FORUM), &[1, 2, 3]);
        let ids = |seen: Observation| seen.changes.iter().map(|change| change.message_id).collect::<Vec<_>>();
        assert_eq!(ids(topic.settle(LIMIT, QUIET).await), [1]);
        assert_eq!(ids(whole_chat.settle(LIMIT, QUIET).await), [1, 2, 3]);
    }

    #[tokio::test(start_paused = true)]
    async fn deletions_without_a_chat_are_matched_by_message_and_other_chats_are_not_recorded() {
        let (client, recorder) = Client::recording();
        let telegram = Telegram::attach(client);
        let watcher = telegram.watch(followed(&telegram, 7, None).await);
        let unconfigured = telegram.watch(Place { chat_id: 8, topic: None });
        recorder.feed(TestMessage::private(7, "mine").id(1).outgoing(true)).await;
        recorder.feed(TestMessage::private(8, "not configured").id(2)).await;
        telegram.updates.delete(None, &[1, 2]);
        assert_eq!(watcher.settle(LIMIT, QUIET).await.changes, [Change { kind: ChangeKind::Deleted, message_id: 1 }]);
        assert_eq!(unconfigured.settle(LIMIT, QUIET).await.changes, []);
    }

    #[tokio::test]
    async fn topics_reach_every_kind_of_message() {
        let (client, recorder) = Client::recording();
        let telegram = Telegram::attach(client);
        let place = followed(&telegram, FORUM, Some(12)).await;
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        for file in [None, Some(file)] {
            telegram.send(place, &Outgoing { text: Some("hi".into()), file, reply_to: None }).await.unwrap();
        }
        let replies: Vec<_> = recorder
            .calls()
            .into_iter()
            .filter_map(|call| match call.kind {
                CallKind::SendMessage { reply_to_message_id, .. } | CallKind::SendMedia { reply_to_message_id, .. } => {
                    Some(reply_to_message_id)
                }
                _ => None,
            })
            .collect();
        assert_eq!(replies, [Some(12), Some(12)]);
    }

    fn found(message_id: i32, user_id: i64) -> Reply {
        let vector = |count: i32| [0x1cb5_c415_i32, count];
        let mut body = Vec::new();
        let mut put = |words: &[i32]| body.extend(words.iter().flat_map(|word| word.to_le_bytes()));
        put(&[0x1d73_e7ea]);
        put(&vector(1));
        put(&[0xf901_a47e_u32 as i32, 0, 0, message_id, 0x5951_1722, user_id as i32, 0, 1, 0]);
        (0..3).for_each(|_| put(&vector(0)));
        Reply::Raw(body)
    }

    #[tokio::test]
    async fn a_reply_must_point_into_the_same_chat() {
        for (owner, allowed) in [(42, true), (99, false)] {
            let (client, script) = TestBuilder::new().user(1000, false).scripted();
            script.auto_reply(true).reply_next("messages.getMessages", found(20, owner));
            let telegram = Telegram::attach(client);
            let outgoing = Outgoing { text: Some("hi".into()), reply_to: Some(20), ..Outgoing::default() };
            let sent = telegram.send(Place { chat_id: 42, topic: None }, &outgoing).await;
            assert_eq!(sent.is_ok(), allowed, "{sent:?}");
            assert_eq!(script.sent_texts(42).len(), usize::from(allowed));
        }
    }

    #[tokio::test]
    async fn messages_of_other_chats_are_never_shown() {
        for (owner, shown) in [(42, 1), (99, 0)] {
            let (client, script) = TestBuilder::new().user(1000, false).scripted();
            script.auto_reply(true).reply_next("messages.getMessages", found(20, owner));
            script.reply_next("messages.getHistory", found(20, owner));
            let messages = Telegram::attach(client).messages(Place { chat_id: 42, topic: None }, &[20]).await.unwrap();
            assert_eq!(messages.len(), shown);
        }
    }

    #[tokio::test]
    async fn a_message_missing_from_the_lookup_is_found_in_the_history() {
        let (client, script) = TestBuilder::new().user(1000, false).scripted();
        script.auto_reply(true).reply_next("messages.getMessages", found(19, 42));
        script.reply_next("messages.getHistory", found(20, 42));
        let messages = Telegram::attach(client).messages(Place { chat_id: 42, topic: None }, &[20]).await.unwrap();
        assert_eq!(messages.iter().map(|message| message.id).collect::<Vec<_>>(), [20]);
    }

    #[tokio::test]
    async fn the_chat_with_login_codes_is_refused() {
        let (client, recorder) = Client::recording();
        recorder.know_user(TestUser::new(LOGIN_CODES_CHAT));
        let chat = AllowedChat { alias: "codes".into(), id: ChatId::Number(LOGIN_CODES_CHAT), topic: None };
        assert!(Telegram::attach(client).place(&chat).await.unwrap_err().problem.contains("login codes"));
    }

    #[tokio::test]
    async fn the_web_login_is_approved_by_the_account() {
        let (client, script) = TestBuilder::new().user(1000, false).scripted();
        script.fail_next("auth.acceptLoginToken", Error::Timeout);
        assert!(Telegram::attach(client).approve_web_login(vec![1, 2, 3]).await.is_err());
        let calls: Vec<_> = script.calls().iter().map(|call| call.method).collect();
        assert_eq!(calls, ["auth.acceptLoginToken"]);
    }

    #[tokio::test(start_paused = true)]
    async fn connecting_waits_until_updates_arrive() {
        let (client, recorder) = Client::recording();
        let telegram = Telegram::attach(client);
        let state = tokio::time::Instant::now();
        telegram.receive_updates().await.unwrap();
        assert!(state.elapsed() < START_LIMIT);
        assert!(!recorder.calls().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn updates_resume_after_a_failed_start() {
        let (client, script) = TestBuilder::new().user(1000, false).scripted();
        script.auto_reply(true).fail_next("updates.getState", Error::Timeout);
        let telegram = Telegram::attach(client.clone());
        let watcher = telegram.watch(followed(&telegram, 7, None).await);
        let listener = tokio::spawn(Telegram::listen(client));
        tokio::time::sleep(RESTART_DELAY * 2).await;
        script.push_stream(TestMessage::private(7, "hello").id(2)).await.unwrap();
        assert_eq!(watcher.settle(LIMIT, QUIET).await.changes.len(), 1);
        listener.abort();
    }
}
