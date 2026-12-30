use vaegram::escape_html;
use vaegram::types::{RichBlock, RichBlockKind, RichText, RichTextKind};

use super::mapping::MessageMapper;
use crate::screen::{BlockView, ButtonView};

pub(super) struct RichMapper;

impl RichMapper {
    pub fn blocks(blocks: &[RichBlock]) -> Vec<BlockView> {
        blocks.iter().map(Self::block).collect()
    }

    fn block(block: &RichBlock) -> BlockView {
        let kind = block.kind();
        let name = MessageMapper::variant(&format!("{kind:?}"));
        let view = BlockView::new(name);
        match kind {
            RichBlockKind::Paragraph(text) | RichBlockKind::Footer(text) | RichBlockKind::Thinking(text) => {
                view.html(Self::html(&text))
            }
            RichBlockKind::Heading { level, text, .. } => {
                BlockView::new(format!("heading{level}")).html(Self::html(&text))
            }
            RichBlockKind::Preformatted { text, language, .. } => {
                view.html(format!("<pre language=\"{}\">{}</pre>", escape_html(&language), Self::html(&text)))
            }
            RichBlockKind::Math(source) => view.html(escape_html(&source)),
            RichBlockKind::List(items) => view.children(
                items
                    .iter()
                    .map(|item| {
                        let label = match (item.has_checkbox(), item.is_checked()) {
                            (true, true) => "[x]",
                            (true, false) => "[ ]",
                            (false, _) => item.label(),
                        };
                        BlockView::new("item").html(escape_html(label)).children(Self::blocks(item.content()))
                    })
                    .collect(),
            ),
            RichBlockKind::BlockQuote { blocks, credit, .. }
            | RichBlockKind::ExpandableBlockQuote { blocks, credit, .. } => {
                view.html(Self::optional(credit.as_ref())).children(Self::blocks(&blocks))
            }
            RichBlockKind::PullQuote { text, .. } => view.html(Self::html(&text)),
            RichBlockKind::Collage { blocks, .. } | RichBlockKind::Slideshow { blocks, .. } => {
                view.children(Self::blocks(&blocks))
            }
            RichBlockKind::Details { summary, blocks, .. } => {
                view.html(Self::html(&summary)).children(Self::blocks(&blocks))
            }
            RichBlockKind::Table { title, rows, .. } => {
                let mut view = view.html(Self::optional(title.as_ref()));
                view.rows = rows
                    .iter()
                    .map(|row| row.iter().map(|cell| Self::optional(cell.text().as_ref())).collect())
                    .collect();
                view
            }
            RichBlockKind::Buttons { buttons, .. } => {
                let mut view = view;
                view.buttons = buttons
                    .iter()
                    .map(|button| {
                        let mapped = button.action().map(|action| MessageMapper::inline_button(&action));
                        ButtonView {
                            text: button.text().into(),
                            style: MessageMapper::variant(&format!("{:?}", button.button_style())),
                            action: mapped.as_ref().map_or("other", |button| button.action),
                            value: mapped.and_then(|button| button.value),
                        }
                    })
                    .collect();
                view
            }
            _ => view,
        }
    }

    fn optional(text: Option<&RichText>) -> String {
        text.map(Self::html).unwrap_or_default()
    }

    fn html(text: &RichText) -> String {
        let wrap = |tag: &str, inner: &RichText| format!("<{tag}>{}</{tag}>", Self::html(inner));
        match text.kind() {
            RichTextKind::Concat(parts) => parts.iter().map(Self::html).collect(),
            RichTextKind::Bold(inner) => wrap("b", &inner),
            RichTextKind::Italic(inner) => wrap("i", &inner),
            RichTextKind::Underline(inner) => wrap("u", &inner),
            RichTextKind::Strikethrough(inner) => wrap("s", &inner),
            RichTextKind::Spoiler(inner) => wrap("tg-spoiler", &inner),
            RichTextKind::Subscript(inner) => wrap("sub", &inner),
            RichTextKind::Superscript(inner) => wrap("sup", &inner),
            RichTextKind::Marked(inner) => wrap("mark", &inner),
            RichTextKind::Code(inner) => wrap("code", &inner),
            RichTextKind::Url { text, url, .. } => {
                format!("<a href=\"{}\">{}</a>", escape_html(&url), Self::html(&text))
            }
            _ => escape_html(&text.text()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vaegram::types::{RichMessage, RichTableCell};

    #[test]
    fn headings_and_tables_keep_their_shape() {
        let rich = RichMessage::builder()
            .blocks([
                RichBlock::heading(2, "Plans <new>"),
                RichBlock::table([vec![RichTableCell::new("Pro"), RichTableCell::new("$5")]]),
            ])
            .build();
        let views = RichMapper::blocks(&rich.blocks());
        assert_eq!((views[0].kind.as_str(), views[0].html.as_str()), ("heading2", "Plans &lt;new&gt;"));
        assert_eq!(views[1].rows, [["Pro", "$5"]]);
    }
}
