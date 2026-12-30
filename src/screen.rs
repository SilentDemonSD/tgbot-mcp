use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Screen {
    pub chat: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub topic: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub press: Option<PressOutcome>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<Change>,
    pub timed_out: bool,
    pub messages: Vec<MessageView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Change {
    pub kind: ChangeKind,
    pub message_id: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    New,
    Edited,
    Deleted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PressOutcome {
    Answer {
        #[serde(skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        alert: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        url: Option<String>,
    },
    NoAnswer,
    SentText {
        message_id: i32,
    },
    Url {
        url: String,
    },
    SwitchInline {
        query: String,
        same_chat: bool,
    },
    Copy {
        text: String,
    },
    Profile {
        user_id: i64,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MessageView {
    pub id: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    pub outgoing: bool,
    pub edited: bool,
    pub html: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rich_blocks: Vec<BlockView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keyboard: Option<KeyboardView>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BlockView {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub html: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<BlockView>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<Vec<String>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub buttons: Vec<ButtonView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KeyboardView {
    pub kind: KeyboardKind,
    pub rows: Vec<Vec<ButtonView>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyboardKind {
    Inline,
    Reply,
    Removed,
    ForceReply,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ButtonView {
    pub text: String,
    pub style: String,
    pub action: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

impl BlockView {
    pub fn new(kind: impl Into<String>) -> Self {
        Self { kind: kind.into(), html: String::new(), children: Vec::new(), rows: Vec::new(), buttons: Vec::new() }
    }

    pub fn html(mut self, html: String) -> Self {
        self.html = html;
        self
    }

    pub fn children(mut self, children: Vec<BlockView>) -> Self {
        self.children = children;
        self
    }
}

impl MessageView {
    pub fn button_names(&self) -> String {
        let names: Vec<_> = self
            .keyboard
            .iter()
            .flat_map(|keyboard| keyboard.rows.iter().enumerate())
            .flat_map(|(row, buttons)| {
                buttons.iter().enumerate().map(move |(column, button)| format!("`{}` ({row},{column})", button.text))
            })
            .collect();
        if names.is_empty() { "none".into() } else { names.join(", ") }
    }
}
