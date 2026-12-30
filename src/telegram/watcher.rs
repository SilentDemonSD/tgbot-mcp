use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use tokio::sync::broadcast::{Receiver, error::RecvError};
use tokio::time::{Instant, timeout_at};

use super::Place;
use crate::screen::{Change, ChangeKind};

const FIRST_CHANNEL_ID: i64 = -1_000_000_000_000;

#[derive(Debug, Clone, Copy)]
pub(super) struct Update {
    pub place: Place,
    pub message_id: i32,
    pub kind: ChangeKind,
}

#[derive(Default)]
pub(super) struct SeenMessages {
    places: Mutex<HashMap<(Option<i64>, i32), Place>>,
}

impl SeenMessages {
    pub fn remember(&self, place: Place, message_id: i32) {
        let channel = (place.chat_id < FIRST_CHANNEL_ID).then_some(place.chat_id);
        self.places.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).insert((channel, message_id), place);
    }

    pub fn place(&self, chat_id: i64, message_id: i32) -> Option<Place> {
        self.places.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).get(&(Some(chat_id), message_id)).copied()
    }

    pub fn place_without_chat(&self, message_id: i32) -> Option<Place> {
        self.places.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).get(&(None, message_id)).copied()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    pub changes: Vec<Change>,
    pub timed_out: bool,
}

pub struct Watcher {
    updates: Receiver<Update>,
    place: Place,
}

impl Watcher {
    pub(super) fn new(updates: Receiver<Update>, place: Place) -> Self {
        Self { updates, place }
    }

    pub async fn settle(mut self, limit: Duration, quiet: Duration) -> Observation {
        let end = Instant::now() + limit;
        let mut deadline = end;
        let mut changes: Vec<Change> = Vec::new();
        loop {
            match timeout_at(deadline, self.updates.recv()).await {
                Ok(Ok(update)) if update.place == self.place => {
                    Self::merge(&mut changes, update);
                    deadline = end.min(Instant::now() + quiet);
                }
                Ok(Ok(_) | Err(RecvError::Lagged(_))) => {}
                Ok(Err(RecvError::Closed)) | Err(_) => break,
            }
        }
        let timed_out = Instant::now() >= end;
        Observation { changes, timed_out }
    }

    fn merge(changes: &mut Vec<Change>, update: Update) {
        let change = Change { kind: update.kind, message_id: update.message_id };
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
    use tokio::sync::broadcast;

    const PLACE: Place = Place { chat_id: 1, topic: None };

    #[tokio::test(start_paused = true)]
    async fn collects_until_quiet_and_folds_edits_into_new_messages() {
        let (sender, receiver) = broadcast::channel(8);
        let watcher = Watcher::new(receiver, PLACE);
        for (message_id, kind) in [(5, ChangeKind::New), (5, ChangeKind::Edited), (4, ChangeKind::Deleted)] {
            sender.send(Update { place: PLACE, message_id, kind }).unwrap();
        }
        let started = Instant::now();
        let seen = watcher.settle(Duration::from_secs(8), Duration::from_millis(700)).await;
        assert_eq!(started.elapsed(), Duration::from_millis(700));
        assert!(!seen.timed_out);
        assert_eq!(
            seen.changes,
            [Change { kind: ChangeKind::New, message_id: 5 }, Change { kind: ChangeKind::Deleted, message_id: 4 }]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn silence_times_out() {
        let (_sender, receiver) = broadcast::channel(8);
        let seen = Watcher::new(receiver, PLACE).settle(Duration::from_secs(8), Duration::from_millis(700)).await;
        assert!(seen.timed_out && seen.changes.is_empty());
    }
}
