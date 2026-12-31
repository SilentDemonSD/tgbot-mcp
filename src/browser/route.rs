const STILL_MS: u32 = 500;
const OPEN_CHAT: &str = "#column-center";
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
    pub message_id: i32,
}

impl Route {
    fn is_channel(&self) -> bool {
        self.chat_id < -CHANNEL_PREFIX
    }

    fn web_chat_id(&self) -> i64 {
        if self.is_channel() { self.chat_id + CHANNEL_PREFIX } else { self.chat_id }
    }

    fn web_message_id(&self) -> i64 {
        i64::from(self.message_id) + if self.is_channel() { CHANNEL_MESSAGE_OFFSET } else { 0 }
    }

    pub fn url(&self) -> String {
        let thread = self.topic.map(|topic| format!("&thread={topic}")).unwrap_or_default();
        format!("https://web.telegram.org/k/#{}?message={}{thread}", self.web_chat_id(), self.message_id)
    }

    fn bubble(&self) -> String {
        format!(".bubble[data-mid=\"{}\"][data-peer-id=\"{}\"]", self.web_message_id(), self.web_chat_id())
    }

    pub fn selector(&self, shot: Shot) -> String {
        match shot {
            Shot::Message => self.bubble(),
            Shot::Chat => OPEN_CHAT.into(),
        }
    }

    pub fn ready(&self) -> String {
        format!(
            "(() => {{ const bubble = document.querySelector('{}'), now = performance.now(); if (!bubble) return false; const {{ left, right, top, height }} = bubble.getBoundingClientRect(); const look = [left, top, height, bubble.innerText].join(); if (window.shownBubble !== bubble || window.shownLook !== look) Object.assign(window, {{ shownBubble: bubble, shownLook: look, shownSince: now }}); return now - window.shownSince >= {STILL_MS} && left >= 0 && right <= innerWidth + 1 && document.fonts.status === 'loaded' && [...bubble.querySelectorAll('img')].every(image => image.complete); }})()",
            self.bubble()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_chat_uses_plain_ids() {
        let route = Route { chat_id: 42, topic: None, message_id: 7 };
        assert_eq!(route.url(), "https://web.telegram.org/k/#42?message=7");
        assert_eq!(route.bubble(), ".bubble[data-mid=\"7\"][data-peer-id=\"42\"]");
    }

    #[test]
    fn topic_in_a_supergroup_uses_web_ids() {
        let route = Route { chat_id: -1001234567890, topic: Some(12), message_id: 7 };
        assert_eq!(route.url(), "https://web.telegram.org/k/#-1234567890?message=7&thread=12");
        assert_eq!(route.bubble(), ".bubble[data-mid=\"4294967303\"][data-peer-id=\"-1234567890\"]");
    }
}
