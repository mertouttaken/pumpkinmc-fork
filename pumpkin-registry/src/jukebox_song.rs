use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JukeboxSong {
    sound_event: String,
    description: Description,
    pub length_in_seconds: f32,
    comparator_output: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Description {
    translate: String,
}
