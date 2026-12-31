use serde_json::json;

const STILL_MS: u32 = 500;
const TALLEST: u32 = 3800;
const OPEN_CHAT: &str = "#column-center";
const FRAME: &str = "#tgbot-frame";
const CHANNEL_PREFIX: i64 = 1_000_000_000_000;
const CHANNEL_MESSAGE_OFFSET: i64 = 0x1_0000_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shot {
    Message,
    Chat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Route {
    pub chat_id: i64,
    pub topic: Option<i32>,
    pub first_id: i32,
    pub message_id: i32,
}

impl Route {
    fn is_channel(&self) -> bool {
        self.chat_id < -CHANNEL_PREFIX
    }

    fn web_chat_id(&self) -> i64 {
        if self.is_channel() { self.chat_id + CHANNEL_PREFIX } else { self.chat_id }
    }

    fn web_message_id(&self, id: i32) -> i64 {
        i64::from(id) + if self.is_channel() { CHANNEL_MESSAGE_OFFSET } else { 0 }
    }

    fn hash(&self) -> String {
        let thread = self.topic.map(|topic| format!("&thread={topic}")).unwrap_or_default();
        format!("#{}?message={}{thread}", self.web_chat_id(), self.message_id)
    }

    pub fn url(&self) -> String {
        format!("https://web.telegram.org/k/{}", self.hash())
    }

    pub fn newest_url(&self) -> String {
        let thread = self.topic.map(|topic| format!("?thread={topic}")).unwrap_or_default();
        format!("https://web.telegram.org/k/#{}{thread}", self.web_chat_id())
    }

    pub fn selector(shot: Shot) -> &'static str {
        match shot {
            Shot::Message => FRAME,
            Shot::Chat => OPEN_CHAT,
        }
    }

    pub fn page_input(&self, turn: u64, may_grow: bool) -> String {
        json!({
            "turn": turn,
            "peer": self.web_chat_id().to_string(),
            "first": self.web_message_id(self.first_id).to_string(),
            "last": self.web_message_id(self.message_id).to_string(),
            "hash": self.hash(),
            "still": STILL_MS,
            "tallest": TALLEST,
            "mayGrow": may_grow,
        })
        .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_chat_uses_plain_ids() {
        let route = Route { chat_id: 42, topic: None, first_id: 6, message_id: 7 };
        assert_eq!(route.url(), "https://web.telegram.org/k/#42?message=7");
        assert_eq!(route.newest_url(), "https://web.telegram.org/k/#42");
        let input = route.page_input(1, true);
        assert!(
            [r#""peer":"42""#, r#""first":"6""#, r#""last":"7""#].iter().all(|part| input.contains(part)),
            "{input}"
        );
    }

    #[test]
    fn topic_in_a_supergroup_uses_web_ids() {
        let route = Route { chat_id: -1001234567890, topic: Some(12), first_id: 7, message_id: 7 };
        assert_eq!(route.url(), "https://web.telegram.org/k/#-1234567890?message=7&thread=12");
        assert_eq!(route.newest_url(), "https://web.telegram.org/k/#-1234567890?thread=12");
        let input = route.page_input(1, true);
        assert!(input.contains(r#""last":"4294967303""#) && input.contains(r#""peer":"-1234567890""#), "{input}");
    }
}
