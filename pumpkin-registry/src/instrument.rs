use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Instrument {
    pub sound_event: String,
    pub use_duration: f32,
    pub range: f32,
    //  description: TextComponent<'static>,
}
