use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::{Instant, timeout_at};

use super::Place;
use crate::screen::{Change, ChangeKind};

const FIRST_CHANNEL_ID: i64 = -1_000_000_000_000;
const SEEN_PER_CHAT: usize = 1024;

#[derive(Default)]
struct SeenMessages {
    chats: HashMap<Option<i64>, VecDeque<(i32, Place)>>,
}

impl SeenMessages {
    fn remember(&mut self, place: Place, message_id: i32) {
        let channel = (place.chat_id < FIRST_CHANNEL_ID).then_some(place.chat_id);
        if channel.is_some() && place.topic.is_none() {
            return;
        }
        let messages = self.chats.entry(channel).or_default();
        if messages.iter().any(|(id, _)| *id == message_id) {
            return;
        }
        if messages.len() == SEEN_PER_CHAT {
            messages.pop_front();
        }
        messages.push_back((message_id, place));
    }

    fn place(&self, channel: Option<i64>, message_id: i32) -> Option<Place> {
        let known = self.chats.get(&channel).and_then(|messages| messages.iter().find(|(id, _)| *id == message_id));
        known.map(|(_, place)| *place).or(channel.map(|chat_id| Place { chat_id, topic: None }))
    }
}

#[derive(Default)]
pub(super) struct Updates {
    seen: Mutex<SeenMessages>,
    watchers: Mutex<Vec<(Place, UnboundedSender<Change>)>>,
}

impl Updates {
    pub fn watch(&self, place: Place) -> Watcher {
        let (sender, changes) = unbounded_channel();
        let mut watchers = self.watchers.lock().unwrap_or_else(PoisonError::into_inner);
        watchers.retain(|(_, sender)| !sender.is_closed());
        watchers.push((place, sender));
        Watcher { changes, after: 0 }
    }

    pub fn remember(&self, place: Place, message_id: i32) {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner).remember(place, message_id);
    }

    pub fn publish(&self, place: Place, change: Change) {
        for (watched, sender) in self.watchers.lock().unwrap_or_else(PoisonError::into_inner).iter() {
            if watched.chat_id == place.chat_id && (watched.topic.is_none() || watched.topic == place.topic) {
                let _ = sender.send(change.clone());
            }
        }
    }

    pub fn delete(&self, channel: Option<i64>, message_ids: &[i32]) {
        for &message_id in message_ids {
            let place = self.seen.lock().unwrap_or_else(PoisonError::into_inner).place(channel, message_id);
            if let Some(place) = place {
                self.publish(place, Change { kind: ChangeKind::Deleted, message_id });
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    pub changes: Vec<Change>,
    pub timed_out: bool,
}

pub struct Watcher {
    changes: UnboundedReceiver<Change>,
    after: i32,
}

impl Watcher {
    pub fn after(self, message_id: i32) -> Self {
        Self { after: message_id, ..self }
    }

    pub async fn settle(mut self, limit: Duration, quiet: Duration) -> Observation {
        let end = Instant::now() + limit;
        let mut deadline = end;
        let mut changes = Vec::new();
        while let Ok(Some(change)) = timeout_at(deadline, self.changes.recv()).await {
            if change.kind == ChangeKind::New && change.message_id < self.after {
                continue;
            }
            Self::merge(&mut changes, change);
            deadline = end.min(Instant::now() + quiet);
        }
        Observation { changes, timed_out: deadline == end }
    }

    fn merge(changes: &mut Vec<Change>, change: Change) {
        match changes.iter_mut().find(|existing| existing.message_id == change.message_id) {
            Some(existing) if existing.kind == ChangeKind::New && change.kind == ChangeKind::Edited => {}
            Some(existing) => *existing = change,
            None => changes.push(change),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACE: Place = Place { chat_id: 1, topic: None };
    const LIMIT: Duration = Duration::from_secs(8);
    const QUIET: Duration = Duration::from_millis(700);

    #[tokio::test(start_paused = true)]
    async fn collects_until_quiet_and_folds_edits_into_new_messages() {
        let updates = Updates::default();
        let watcher = updates.watch(PLACE);
        for (message_id, kind) in [(5, ChangeKind::New), (5, ChangeKind::Edited), (4, ChangeKind::Deleted)] {
            updates.publish(PLACE, Change { kind, message_id });
        }
        let started = Instant::now();
        let seen = watcher.settle(LIMIT, QUIET).await;
        assert_eq!(started.elapsed(), QUIET);
        assert!(!seen.timed_out);
        assert_eq!(
            seen.changes,
            [Change { kind: ChangeKind::New, message_id: 5 }, Change { kind: ChangeKind::Deleted, message_id: 4 }]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn messages_older_than_the_action_are_not_its_result() {
        let updates = Updates::default();
        let watcher = updates.watch(PLACE).after(6);
        updates.publish(PLACE, Change { kind: ChangeKind::New, message_id: 5 });
        let late = async {
            tokio::time::sleep(Duration::from_secs(1)).await;
            updates.publish(PLACE, Change { kind: ChangeKind::New, message_id: 7 });
        };
        let (seen, ()) = tokio::join!(watcher.settle(LIMIT, QUIET), late);
        assert_eq!(seen.changes, [Change { kind: ChangeKind::New, message_id: 7 }]);
    }

    #[tokio::test(start_paused = true)]
    async fn silence_times_out() {
        let updates = Updates::default();
        let seen = updates.watch(PLACE).settle(LIMIT, QUIET).await;
        assert!(seen.timed_out && seen.changes.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn changes_that_never_stop_time_out() {
        let updates = Updates::default();
        let started = Instant::now();
        let endless = async {
            loop {
                updates.publish(PLACE, Change { kind: ChangeKind::Edited, message_id: 5 });
                tokio::time::sleep(QUIET / 2).await;
            }
        };
        let seen = tokio::select! {
            seen = updates.watch(PLACE).settle(LIMIT, QUIET) => seen,
            () = endless => unreachable!(),
        };
        assert_eq!((started.elapsed(), seen.timed_out, seen.changes.len()), (LIMIT, true, 1));
    }

    #[test]
    fn seen_messages_are_bounded_per_chat() {
        let mut seen = SeenMessages::default();
        let channel = FIRST_CHANNEL_ID - 5;
        seen.remember(PLACE, 1);
        for id in 0..=SEEN_PER_CHAT as i32 {
            seen.remember(Place { chat_id: channel, topic: Some(12) }, id);
            seen.remember(Place { chat_id: channel - 1, topic: None }, id);
        }
        assert_eq!(seen.chats[&Some(channel)].len(), SEEN_PER_CHAT);
        assert!(!seen.chats.contains_key(&Some(channel - 1)));
        assert_eq!(seen.place(Some(channel), 0), Some(Place { chat_id: channel, topic: None }));
        assert_eq!(seen.place(None, 1), Some(PLACE));
    }
}
