mod mapping;
mod rich;
mod watcher;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio::sync::{Mutex, broadcast};
use vaegram::filters;
use vaegram::types::{ButtonRef, ClickResult, Message, Text};
use vaegram::{Client, ClientBuilder};

use crate::chats::AllowedChat;
use crate::config::{ChatId, Config};
use crate::error::{Failure, Result};
use crate::screen::{ChangeKind, MessageView, PressOutcome};

pub use mapping::MessageMapper;
pub use watcher::{Observation, Watcher};
use watcher::{SeenMessages, Update};

const GENERAL_TOPIC: i32 = 1;
const PEER_LOOKUP_DIALOGS: usize = 200;
const UPDATE_BUFFER: usize = 256;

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
    updates: broadcast::Sender<Update>,
    seen: Arc<SeenMessages>,
    chat_ids: Mutex<HashMap<ChatId, i64>>,
}

impl Telegram {
    fn builder(config: &Config) -> ClientBuilder {
        Client::builder("account", config.api_id, config.api_hash.clone()).workdir(&config.data_dir)
    }

    pub async fn login(config: &Config) -> Result<String> {
        tokio::fs::create_dir_all(&config.data_dir)
            .await
            .map_err(|error| Failure::new(error, "Check that data_dir can be created."))?;
        let client = Self::builder(config).start().await?;
        let name = client.get_me().await?.full_name();
        client.close().await;
        Ok(name)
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
        let runner = telegram.client.clone();
        tokio::spawn(async move {
            if let Err(error) = runner.run().await {
                eprintln!("telegram updates stopped: {error}");
            }
        });
        Ok(telegram)
    }

    pub fn attach(client: Client) -> Self {
        let (updates, _) = broadcast::channel(UPDATE_BUFFER);
        let seen = Arc::new(SeenMessages::default());
        let telegram = Self { client, updates, seen, chat_ids: Mutex::default() };
        telegram.register_handlers();
        telegram
    }

    fn register_handlers(&self) {
        let (sender, seen) = (self.updates.clone(), self.seen.clone());
        self.client.on_message(filters::all(), move |message| {
            Self::publish(&sender, &seen, &message, ChangeKind::New);
            async { Ok(()) }
        });
        let (sender, seen) = (self.updates.clone(), self.seen.clone());
        self.client.on_edited_message(filters::all(), move |message| {
            Self::publish(&sender, &seen, &message, ChangeKind::Edited);
            async { Ok(()) }
        });
        let (sender, seen) = (self.updates.clone(), self.seen.clone());
        self.client.on_deleted_messages(filters::all(), move |deleted| {
            for message_id in deleted.message_ids {
                let place = match &deleted.chat {
                    Some(chat) => seen.place(chat.id, message_id).or(Some(Place { chat_id: chat.id, topic: None })),
                    None => seen.place_without_chat(message_id),
                };
                if let Some(place) = place {
                    let _ = sender.send(Update { place, message_id, kind: ChangeKind::Deleted });
                }
            }
            async { Ok(()) }
        });
    }

    fn publish(sender: &broadcast::Sender<Update>, seen: &SeenMessages, message: &Message, kind: ChangeKind) {
        let place = Self::place_of(message);
        seen.remember(place, message.id);
        let _ = sender.send(Update { place, message_id: message.id, kind });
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
        let mut chat_ids = self.chat_ids.lock().await;
        let chat_id = match chat_ids.get(&chat.id) {
            Some(id) => *id,
            None => {
                let id = self.find_chat(&chat.id).await?;
                chat_ids.insert(chat.id.clone(), id);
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
        Watcher::new(self.updates.subscribe(), place)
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
        let messages = self.client.get_messages(place.chat_id, ids).await?.into_iter().flatten().collect();
        self.describe(place, messages).await
    }

    async fn describe(&self, place: Place, messages: Vec<Message>) -> Result<Vec<MessageView>> {
        let mut views = Vec::with_capacity(messages.len());
        for message in messages.into_iter().filter(|message| Self::belongs(message, place)) {
            self.seen.remember(place, message.id);
            let partial = message.rich_message.as_ref().is_some_and(|rich| rich.is_partial);
            let full = if partial { self.client.get_rich_message(place.chat_id, message.id).await? } else { None };
            views.push(MessageMapper::view(full.as_ref().unwrap_or(&message)));
        }
        Ok(views)
    }

    fn belongs(message: &Message, place: Place) -> bool {
        place.topic.is_none() || Self::place_of(message).topic == place.topic || Some(message.id) == place.topic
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
        let text = Text::new().plain(outgoing.text.clone().unwrap_or_default());
        let sent = match &outgoing.file {
            None => {
                let mut request = self.client.send_message(place.chat_id, text);
                if let Some(topic) = place.topic {
                    request = request.message_thread_id(topic);
                }
                if let Some(message_id) = outgoing.reply_to {
                    request = request.reply_to(message_id);
                }
                request.await?
            }
            Some(path) if Self::is_photo(path) => {
                let mut request = self.client.send_photo(place.chat_id, path).caption(text);
                if let Some(topic) = place.topic {
                    request = request.message_thread_id(topic);
                }
                if let Some(message_id) = outgoing.reply_to {
                    request = request.reply_to(message_id);
                }
                request.await?
            }
            Some(path) => {
                let mut request = self.client.send_document(place.chat_id, path).caption(text);
                if let Some(topic) = place.topic {
                    request = request.message_thread_id(topic);
                }
                if let Some(message_id) = outgoing.reply_to {
                    request = request.reply_to(message_id);
                }
                request.await?
            }
        };
        self.seen.remember(place, sent.id);
        Ok(sent.id)
    }

    fn is_photo(path: &Path) -> bool {
        path.extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| ["jpg", "jpeg", "png", "webp"].contains(&extension.to_ascii_lowercase().as_str()))
    }

    pub async fn press(&self, place: Place, message_id: i32, choice: &ButtonChoice) -> Result<PressOutcome> {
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
        let outcome = match message.click(button).await {
            Ok(ClickResult::Answer(answer)) => {
                PressOutcome::Answer { text: answer.text, alert: answer.is_alert, url: answer.url }
            }
            Ok(ClickResult::Sent(sent)) => PressOutcome::SentText { message_id: sent.id },
            Ok(ClickResult::Url(url)) => PressOutcome::Url { url },
            Ok(ClickResult::SwitchInline { query, is_same_chat, .. }) => {
                PressOutcome::SwitchInline { query, same_chat: is_same_chat }
            }
            Ok(ClickResult::Copy(text)) => PressOutcome::Copy { text },
            Ok(ClickResult::User(user_id)) => PressOutcome::Profile { user_id },
            Ok(_) => {
                return Err(Failure::new("This button type is not supported yet", "Report it as a bug."));
            }
            Err(error) if error.is("BOT_RESPONSE_TIMEOUT") || matches!(error, vaegram::Error::Timeout) => {
                PressOutcome::NoAnswer
            }
            Err(vaegram::Error::InvalidArgument(reason)) => {
                return Err(Failure::new(reason, "This button needs a person or the official app."));
            }
            Err(error) => return Err(error.into()),
        };
        Ok(outcome)
    }

    pub async fn close(&self) {
        self.client.close().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use vaegram::test::{TestChat, TestMessage, TestUser};

    #[tokio::test]
    async fn a_reply_in_the_watched_topic_is_observed_and_others_are_not() {
        let (client, recorder) = Client::recording();
        let telegram = Telegram::attach(client);
        let watcher = telegram.watch(Place { chat_id: -1005, topic: Some(12) });
        let forum = || TestChat::supergroup(-1005).forum(true);
        recorder.feed(TestMessage::in_chat(forum(), TestUser::new(7), "other").id(1).thread_id(15)).await;
        recorder.feed(TestMessage::in_chat(forum(), TestUser::new(7), "mine").id(2).thread_id(12)).await;
        recorder.feed(TestMessage::private(7, "private").id(3)).await;
        let seen = watcher.settle(Duration::from_millis(200), Duration::from_millis(20)).await;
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
}
