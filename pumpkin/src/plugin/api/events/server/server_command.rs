use pumpkin_macros::{Event, cancellable};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerCommandSource {
    Console,
    Rcon,
}

/// A cancellable command from the local console or an authenticated RCON session.
///
/// This event contains information about the command being executed.
#[cancellable]
#[derive(Event, Clone)]
pub struct ServerCommandEvent {
    /// The command being executed.
    pub command: String,
    pub source: ServerCommandSource,
}

impl ServerCommandEvent {
    /// Creates a new instance of `ServerCommandEvent`.
    ///
    /// # Arguments
    /// * `command` - The command being executed.
    ///
    /// # Returns
    /// A new instance of `ServerCommandEvent`.
    #[must_use]
    pub fn new(command: String) -> Self {
        Self {
            command,
            source: ServerCommandSource::Console,
            cancelled: false,
        }
    }
}
