use vaegram::types::{InlineAction, InlineKeyboardButton, KeyboardButton, Media, Message, ReplyMarkup};

use super::ButtonChoice;
use super::rich::RichMapper;
use crate::screen::{ButtonView, KeyboardKind, KeyboardView, MessageView};

pub struct MessageMapper;

impl MessageMapper {
    pub fn view(message: &Message) -> MessageView {
        let from = message
            .from_user
            .as_ref()
            .map(|user| user.full_name())
            .or_else(|| message.sender_chat.as_ref().and_then(|chat| chat.full_name()));
        MessageView {
            id: message.id,
            from,
            outgoing: message.outgoing,
            edited: message.edit_date.is_some() && !message.edit_hidden,
            html: message.html_text(),
            media: message.media.as_ref().map(Self::media),
            reply_to: message.reply_to_message_id,
            service: message.service.as_ref().map(|action| Self::variant(&format!("{action:?}"))),
            rich_blocks: message
                .rich_message
                .as_ref()
                .map(|rich| RichMapper::blocks(&rich.blocks()))
                .unwrap_or_default(),
            keyboard: message.reply_markup().and_then(|markup| Self::keyboard(&markup)),
        }
    }

    pub fn has_button(view: &MessageView, choice: &ButtonChoice) -> bool {
        view.keyboard.as_ref().is_some_and(|keyboard| match choice {
            ButtonChoice::Text(text) => keyboard.rows.iter().flatten().any(|button| button.text == *text),
            ButtonChoice::Position(row, column) => {
                keyboard.rows.get(*row).is_some_and(|buttons| *column < buttons.len())
            }
        })
    }

    fn media(media: &Media) -> String {
        format!("{:?}", media.kind()).to_lowercase()
    }

    pub(super) fn variant(debug: &str) -> String {
        debug.split(|character: char| !character.is_alphanumeric()).next().unwrap_or_default().to_lowercase()
    }

    fn keyboard(markup: &ReplyMarkup) -> Option<KeyboardView> {
        let (kind, rows) = match markup {
            ReplyMarkup::Inline(keyboard) => (
                KeyboardKind::Inline,
                keyboard.rows.iter().map(|row| row.iter().map(Self::inline_button).collect()).collect(),
            ),
            ReplyMarkup::Keyboard(keyboard) => (
                KeyboardKind::Reply,
                keyboard.rows.iter().map(|row| row.iter().map(Self::reply_button).collect()).collect(),
            ),
            ReplyMarkup::Remove(_) => (KeyboardKind::Removed, Vec::new()),
            ReplyMarkup::ForceReply(_) => (KeyboardKind::ForceReply, Vec::new()),
            _ => return None,
        };
        Some(KeyboardView { kind, rows })
    }

    pub(super) fn inline_button(button: &InlineKeyboardButton) -> ButtonView {
        let (action, value) = match &button.action {
            InlineAction::Callback(data) => ("callback", Some(data.clone())),
            InlineAction::CallbackWithPassword(data) => ("callback_with_password", Some(data.clone())),
            InlineAction::Url(url) => ("url", Some(url.clone())),
            InlineAction::SwitchInlineQuery(query) => ("switch_inline", Some(query.clone())),
            InlineAction::SwitchInlineQueryCurrentChat(query) => ("switch_inline_here", Some(query.clone())),
            InlineAction::CopyText(text) => ("copy", Some(text.clone())),
            InlineAction::WebApp(app) => ("web_app", Some(app.url.clone())),
            InlineAction::LoginUrl(login) => ("login", Some(login.url.clone())),
            InlineAction::UserProfile(id) => ("profile", Some(id.to_string())),
            InlineAction::Disabled => ("disabled", None),
            InlineAction::CallbackGame => ("game", None),
            InlineAction::Pay => ("pay", None),
            _ => ("other", None),
        };
        ButtonView { text: button.text.clone(), style: Self::variant(&format!("{:?}", button.style)), action, value }
    }

    fn reply_button(button: &KeyboardButton) -> ButtonView {
        let action = if button.request_contact {
            "request_contact"
        } else if button.request_location {
            "request_location"
        } else if button.request_users.is_some() {
            "request_users"
        } else if button.request_chat.is_some() {
            "request_chat"
        } else if button.request_poll.is_some() {
            "request_poll"
        } else if button.web_app.is_some() {
            "web_app"
        } else {
            "send_text"
        };
        ButtonView {
            text: button.text.clone(),
            style: Self::variant(&format!("{:?}", button.style)),
            action,
            value: button.web_app.as_ref().map(|app| app.url.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vaegram::types::{ButtonStyle, InlineKeyboardMarkup};

    #[test]
    fn button_layout_colour_and_data_survive() {
        let markup = InlineKeyboardMarkup::default()
            .button(InlineKeyboardButton::callback("Pro", "plan:pro").style(ButtonStyle::Primary))
            .row()
            .url("Site", "https://example.com");
        let view = MessageMapper::keyboard(&ReplyMarkup::Inline(markup)).unwrap();
        assert_eq!(view.rows.len(), 2);
        assert_eq!((view.rows[0][0].style.as_str(), view.rows[0][0].value.as_deref()), ("primary", Some("plan:pro")));
        assert_eq!(view.rows[1][0].action, "url");
    }
}
