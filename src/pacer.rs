use std::collections::VecDeque;
use std::time::Duration;

use tokio::sync::Mutex;
use tokio::time::{Instant, sleep};

use crate::error::{Failure, Result};

const HOUR: Duration = Duration::from_secs(3600);
const MINUTE: Duration = Duration::from_secs(60);
const BURST_TIME: Duration = Duration::from_secs(3);
const BURST: usize = 3;
const GROUP_MESSAGES_PER_MINUTE: usize = 20;
const ACTIONS_PER_HOUR: usize = 600;
const SPAM_PAUSE: Duration = HOUR;
pub const LONGEST_SILENT_WAIT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Message { chat_id: i64 },
    Press,
}

impl Action {
    fn is_group_message(&self) -> bool {
        matches!(self, Self::Message { chat_id } if *chat_id < 0)
    }
}

#[derive(Default)]
struct History {
    actions: VecDeque<(Instant, Action)>,
    paused_until: Option<Instant>,
}

impl History {
    fn forget_old(&mut self, now: Instant) {
        while self.actions.front().is_some_and(|(at, _)| now.duration_since(*at) >= HOUR) {
            self.actions.pop_front();
        }
    }

    fn limit(&self, now: Instant, most: usize, time: Duration, counts: impl Fn(&Action) -> bool) -> Duration {
        let oldest = self.actions.iter().rev().filter(|(_, action)| counts(action)).nth(most - 1);
        oldest.map_or(Duration::ZERO, |(at, _)| (*at + time).saturating_duration_since(now))
    }

    fn waits(&self, now: Instant, action: Action) -> [(Duration, &'static str); 4] {
        let pause = self.paused_until.map_or(Duration::ZERO, |until| until.saturating_duration_since(now));
        let group = if action.is_group_message() {
            self.limit(now, GROUP_MESSAGES_PER_MINUTE, MINUTE, |earlier| *earlier == action)
        } else {
            Duration::ZERO
        };
        [
            (pause, "Telegram asked this account to slow down"),
            (self.limit(now, ACTIONS_PER_HOUR, HOUR, |_| true), "The hourly limit of 600 actions is reached"),
            (group, "The limit of 20 messages a minute in a group is reached"),
            (self.limit(now, BURST, BURST_TIME, |_| true), "Actions are coming too fast"),
        ]
    }
}

#[derive(Default)]
pub struct Pacer {
    history: Mutex<History>,
}

impl Pacer {
    pub async fn turn(&self, action: Action) -> Result<()> {
        let mut history = self.history.lock().await;
        let now = Instant::now();
        history.forget_old(now);
        let waits = history.waits(now, action);
        if let Some((wait, reason)) = waits.iter().find(|(wait, _)| *wait > LONGEST_SILENT_WAIT) {
            return Err(Failure::new(
                format!("{reason}, so nothing was sent"),
                format!("Wait {} seconds, then retry. tg_look still works.", wait.as_secs_f64().ceil()),
            ));
        }
        sleep(waits.iter().map(|(wait, _)| *wait).max().unwrap_or_default()).await;
        history.actions.push_back((Instant::now(), action));
        Ok(())
    }

    pub async fn learn(&self, error: &vaegram::Error) {
        let pause = if error.is("PEER_FLOOD") {
            Some(SPAM_PAUSE)
        } else {
            error.flood_wait().filter(|_| !error.is("SLOWMODE_WAIT"))
        };
        if let Some(pause) = pause {
            let mut history = self.history.lock().await;
            history.paused_until = history.paused_until.max(Some(Instant::now() + pause));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vaegram::{Error, RpcError};

    const GROUP: Action = Action::Message { chat_id: -5 };

    #[tokio::test(start_paused = true)]
    async fn a_few_quick_actions_are_free_then_they_are_spaced_out() {
        let (pacer, started) = (Pacer::default(), Instant::now());
        for _ in 0..BURST {
            pacer.turn(Action::Press).await.unwrap();
        }
        assert_eq!(started.elapsed(), Duration::ZERO);
        pacer.turn(Action::Press).await.unwrap();
        assert!(started.elapsed() >= BURST_TIME);
    }

    #[tokio::test(start_paused = true)]
    async fn a_full_group_is_refused_but_other_actions_go_on() {
        let pacer = Pacer::default();
        for _ in 0..GROUP_MESSAGES_PER_MINUTE {
            pacer.turn(GROUP).await.unwrap();
        }
        let refused = pacer.turn(GROUP).await.unwrap_err();
        assert!(refused.problem.contains("20 messages a minute"), "{refused}");
        pacer.turn(Action::Press).await.unwrap();
        pacer.turn(Action::Message { chat_id: -6 }).await.unwrap();
        sleep(MINUTE).await;
        pacer.turn(GROUP).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn an_endless_loop_is_stopped_for_the_hour() {
        let pacer = Pacer::default();
        for _ in 0..ACTIONS_PER_HOUR {
            pacer.turn(Action::Press).await.unwrap();
        }
        assert!(pacer.turn(Action::Press).await.unwrap_err().problem.contains("hourly"));
        sleep(HOUR).await;
        pacer.turn(Action::Press).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_flood_wait_holds_later_actions_back() {
        let pacer = Pacer::default();
        pacer.learn(&Error::Rpc(RpcError::new(420, "SLOWMODE_WAIT", Some(90)))).await;
        pacer.turn(Action::Press).await.unwrap();
        pacer.learn(&Error::Rpc(RpcError::new(420, "FLOOD_WAIT", Some(40)))).await;
        assert!(pacer.turn(Action::Press).await.unwrap_err().next_step.contains("Wait 40 seconds"));
        sleep(Duration::from_secs(36)).await;
        pacer.turn(Action::Press).await.unwrap();
        pacer.learn(&Error::Rpc(RpcError::new(400, "PEER_FLOOD", None))).await;
        assert!(pacer.turn(Action::Press).await.is_err());
    }
}
