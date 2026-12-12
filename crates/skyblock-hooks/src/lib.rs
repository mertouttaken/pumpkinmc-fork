//! Callbacks installed for one Pumpkin server. Hot-path callbacks run inline and must not
//! block, perform I/O, or wait for work dispatched to the game thread.

use std::{future::Future, pin::Pin};

use pumpkin_data::{BlockDirection, BlockStateId, item_stack::ItemStack, screen::WindowType};
use pumpkin_inventory::screen_handler::ClickType;
use pumpkin_protocol::java::server::play::SlotActionType;
use pumpkin_util::{Hand, math::position::BlockPos, permission::PermissionRegistry};

/// Core-owned handles that Skyblock can use without making this crate depend on Pumpkin Core.
pub trait HookContext {
    type Server;
    type Player;
    type World;
    type CommandDispatcher;
}

pub type LifecycleFuture<'a> = Pin<Box<dyn Future<Output = ()> + Send + 'a>>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cancellable {
    #[default]
    Allow,
    Cancel,
}

impl Cancellable {
    #[must_use]
    pub const fn is_cancelled(self) -> bool {
        matches!(self, Self::Cancel)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockInteractionKind {
    LeftClick,
    RightClick,
}

pub struct BlockInteraction {
    pub position: BlockPos,
    pub face: Option<BlockDirection>,
    pub hand: Hand,
    pub kind: BlockInteractionKind,
}

pub struct InventoryClick<'a> {
    pub container_id: u8,
    pub window_type: Option<WindowType>,
    pub click_type: ClickType,
    /// Quick-craft and pickup-all can modify multiple slots. Use the action and button
    /// when deciding whether a packet activates a menu slot or is part of a drag.
    pub action: &'a SlotActionType,
    pub button: i8,
    pub slot: i16,
    pub clicked_item: Option<&'a ItemStack>,
    pub cursor: Option<&'a ItemStack>,
}

#[allow(
    unused_variables,
    reason = "Default hooks deliberately ignore their arguments"
)]
pub trait SkyblockHooks<C: HookContext>: Send + Sync {
    /// Runs before the server accepts players or ticks the world.
    fn on_server_start<'a>(&'a self, server: &'a C::Server) -> LifecycleFuture<'a> {
        Box::pin(std::future::ready(()))
    }

    /// Runs after player connection tasks have finished, while server resources still exist.
    fn on_server_shutdown<'a>(&'a self, server: &'a C::Server) -> LifecycleFuture<'a> {
        Box::pin(std::future::ready(()))
    }

    fn on_player_join(&self, player: &C::Player) {}

    fn on_player_quit(&self, player: &C::Player) {}

    fn on_block_break(
        &self,
        player: &C::Player,
        world: &C::World,
        position: BlockPos,
        state: BlockStateId,
    ) -> Cancellable {
        Cancellable::Allow
    }

    fn on_block_place(
        &self,
        player: &C::Player,
        world: &C::World,
        position: BlockPos,
        state: BlockStateId,
    ) -> Cancellable {
        Cancellable::Allow
    }

    fn on_block_interact(&self, player: &C::Player, interaction: BlockInteraction) -> Cancellable {
        Cancellable::Allow
    }

    /// Returns a replacement state when flowing lava would form cobblestone.
    fn on_fluid_cobble_form(&self, world: &C::World, position: BlockPos) -> Option<BlockStateId> {
        None
    }

    fn on_inventory_click(&self, player: &C::Player, click: InventoryClick<'_>) -> Cancellable {
        Cancellable::Allow
    }

    /// Observes a closed external screen after its slots have been returned to the player.
    fn on_inventory_close(
        &self,
        player: &C::Player,
        container_id: u8,
        window_type: Option<WindowType>,
    ) {
    }

    fn on_command_register(
        &self,
        dispatcher: &mut C::CommandDispatcher,
        permissions: &PermissionRegistry,
    ) {
    }
}
