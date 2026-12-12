#[allow(clippy::wildcard_imports)]
use super::*;

impl JavaClient {
    pub fn handle_close_container(&self, player: &Arc<Player>, container_id: i32) {
        player.on_handled_screen_closed_with_id(container_id);
    }
}
