use std::collections::BTreeMap;

use crate::config::{ChatEntry, ChatId};
use crate::error::{Failure, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllowedChat {
    pub alias: String,
    pub id: ChatId,
    pub topic: Option<i32>,
}

#[derive(Debug, Clone)]
pub struct ChatRegistry {
    entries: BTreeMap<String, ChatEntry>,
}

impl ChatRegistry {
    pub fn new(entries: BTreeMap<String, ChatEntry>) -> Self {
        Self { entries }
    }

    pub fn resolve(&self, alias: &str, topic: Option<i32>) -> Result<AllowedChat> {
        let entry = self.entries.get(alias).ok_or_else(|| {
            let aliases = self.entries.keys().cloned().collect::<Vec<_>>().join(", ");
            Failure::new(format!("Unknown chat `{alias}`"), format!("Use one of: {aliases}."))
        })?;
        let id = match (entry, topic) {
            (ChatEntry::Plain(id), None) => id,
            (ChatEntry::Forum { id, topics }, Some(topic)) if topics.contains(&topic) => id,
            (ChatEntry::Plain(_), Some(_)) => {
                return Err(Failure::new(format!("`{alias}` has no topics"), "Call again without `topic`."));
            }
            (ChatEntry::Forum { topics, .. }, _) => {
                return Err(Failure::new(
                    format!("`{alias}` needs an allowed topic"),
                    format!("Set `topic` to one of: {topics:?}."),
                ));
            }
        };
        Ok(AllowedChat { alias: alias.into(), id: id.clone(), topic })
    }

    pub fn all(&self) -> Vec<AllowedChat> {
        self.entries
            .iter()
            .flat_map(|(alias, entry)| {
                let (id, topics) = match entry {
                    ChatEntry::Plain(id) => (id, vec![None]),
                    ChatEntry::Forum { id, topics } => (id, topics.iter().copied().map(Some).collect()),
                };
                topics.into_iter().map(move |topic| AllowedChat { alias: alias.clone(), id: id.clone(), topic })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry() -> ChatRegistry {
        ChatRegistry::new(BTreeMap::from([
            ("private".into(), ChatEntry::Plain(ChatId::Name("@bot".into()))),
            ("forum".into(), ChatEntry::Forum { id: ChatId::Number(-1005), topics: vec![12, 15] }),
        ]))
    }

    #[test]
    fn only_configured_chats_and_topics_resolve() {
        let registry = registry();
        assert!(registry.resolve("private", None).is_ok());
        assert_eq!(registry.resolve("forum", Some(12)).unwrap().topic, Some(12));
        assert!(registry.resolve("forum", Some(99)).unwrap_err().next_step.contains("12, 15"));
        assert!(registry.resolve("forum", None).is_err());
        assert!(registry.resolve("private", Some(1)).is_err());
        assert!(registry.resolve("-1005", None).unwrap_err().next_step.contains("forum, private"));
    }

    #[test]
    fn every_topic_is_listed() {
        assert_eq!(registry().all().len(), 3);
    }
}
