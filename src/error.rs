use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub problem: String,
    pub next_step: String,
}

pub type Result<T> = std::result::Result<T, Failure>;

impl Failure {
    pub fn new(problem: impl fmt::Display, next_step: impl Into<String>) -> Self {
        Self { problem: problem.to_string(), next_step: next_step.into() }
    }

    pub fn of_action(error: vaegram::Error) -> Self {
        use vaegram::Error;
        let maybe_done = match &error {
            Error::Timeout | Error::Disconnected | Error::Io(_) | Error::Transport(_) => true,
            Error::Rpc(rpc) => !(300..500).contains(&rpc.code) || rpc.is("RANDOM_ID_DUPLICATE"),
            _ => false,
        };
        if maybe_done {
            let next_step = "It may have been done. Do not repeat the action. Call tg_look to see the chat.";
            return Self::new(format!("Telegram did not confirm the action: {error}"), next_step);
        }
        error.into()
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}. {}", self.problem.trim_end_matches('.'), self.next_step)
    }
}

impl std::error::Error for Failure {}

impl From<vaegram::Error> for Failure {
    fn from(error: vaegram::Error) -> Self {
        if matches!(&error, vaegram::Error::Io(cause) if cause.kind() == std::io::ErrorKind::ResourceBusy) {
            return Self::new(
                "Another agent is using the Telegram account",
                "It is freed 2 minutes after that agent's last call. Wait, then retry.",
            );
        }
        let next_step = if let Some(wait) = error.flood_wait() {
            format!("Telegram is rate limiting this account. Wait {} seconds, then retry.", wait.as_secs())
        } else if error.is_unauthorized() {
            "The login is no longer valid. Ask the user to stop this MCP server, run `tgbot-mcp login`, then start it again.".into()
        } else if matches!(error, vaegram::Error::PeerNotFound(_)) {
            "Check the chat in tgbot-mcp.toml and that the test account has joined it.".into()
        } else {
            "Check the chat permissions and the arguments, then retry.".into()
        };
        Self::new(format!("Telegram error: {error}"), next_step)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_agent_is_told_to_wait() {
        let busy = std::io::Error::from(std::io::ErrorKind::ResourceBusy);
        assert!(Failure::from(vaegram::Error::Io(busy)).problem.contains("Another agent"));
    }
}
