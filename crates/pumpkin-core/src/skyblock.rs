//! Pumpkin's binding for the per-server Skyblock callbacks.

use std::sync::Arc;

use pumpkin_data::{
    BlockStateId,
    block_properties::{BedPart, DoubleBlockHalf, OakDoorLikeProperties, WhiteBedLikeProperties},
    tag::{Block as BlockTag, Taggable},
};
use pumpkin_util::math::position::BlockPos;

use skyblock_hooks::{BlockInteraction, BlockInteractionKind, HookContext, SkyblockHooks};

use crate::{
    command::node::dispatcher::CommandDispatcher,
    entity::player::Player,
    plugin::{
        block::block_break::BlockBreakEvent,
        player::player_interact_event::{InteractAction, PlayerInteractEvent},
    },
    server::Server,
    world::World,
};

pub struct PumpkinHookContext;

impl HookContext for PumpkinHookContext {
    type Server = Arc<Server>;
    type Player = Arc<Player>;
    type World = Arc<World>;
    type CommandDispatcher = CommandDispatcher;
}

pub type PumpkinSkyblockHooks = dyn SkyblockHooks<PumpkinHookContext>;

pub(crate) fn authorize_player_interaction(
    server: &Arc<Server>,
    mut event: PlayerInteractEvent,
) -> Option<PlayerInteractEvent> {
    if !cancel_interaction_event(server, &event) {
        return Some(event);
    }
    event.cancelled = true;
    server.plugin_manager.fire_blocking(server, event);
    None
}

fn cancel_interaction_event(server: &Server, event: &PlayerInteractEvent) -> bool {
    let Some(position) = event.clicked_pos else {
        return false;
    };
    let kind = match event.action {
        InteractAction::LeftClickBlock => BlockInteractionKind::LeftClick,
        InteractAction::RightClickBlock => BlockInteractionKind::RightClick,
        InteractAction::LeftClickAir | InteractAction::RightClickAir => return false,
    };
    cancel_block_interaction(
        server,
        &event.player,
        BlockInteraction {
            position,
            face: event.clicked_face,
            hand: event.hand,
            kind,
        },
    )
}

pub(crate) fn cancel_block_interaction(
    server: &Server,
    player: &Arc<Player>,
    interaction: BlockInteraction,
) -> bool {
    server
        .skyblock_hooks
        .as_deref()
        .is_some_and(|hooks| hooks.on_block_interact(player, interaction).is_cancelled())
}

pub(crate) fn cancel_block_place(
    hooks: &PumpkinSkyblockHooks,
    player: &Arc<Player>,
    world: &Arc<World>,
    position: BlockPos,
    state: BlockStateId,
) -> bool {
    if hooks
        .on_block_place(player, world, position, state)
        .is_cancelled()
    {
        return true;
    }
    let block = state.to_block();
    let (other_pos, other_state) = if block.has_tag(&BlockTag::MINECRAFT_BEDS) {
        let mut head = WhiteBedLikeProperties::default(block);
        head.facing = WhiteBedLikeProperties::from_state_id(state).facing;
        head.part = BedPart::Head;
        (
            position.offset(head.facing.to_offset()),
            head.to_state_id(block),
        )
    } else if block.has_tag(&BlockTag::MINECRAFT_DOORS) {
        let mut upper = OakDoorLikeProperties::from_state_id(state);
        upper.half = DoubleBlockHalf::Upper;
        (position.up(), upper.to_state_id(block))
    } else {
        return false;
    };
    hooks
        .on_block_place(player, world, other_pos, other_state)
        .is_cancelled()
}

pub(crate) fn dispatch_block_break(
    server: &Arc<Server>,
    mut event: BlockBreakEvent,
    state: BlockStateId,
) -> (BlockBreakEvent, Option<BlockStateId>) {
    let guarded = event.player.as_ref().zip(server.skyblock_hooks.as_deref());
    let paired =
        guarded.and_then(|_| paired_break_state(&event.world, event.block_position, state));
    let denied = guarded.is_some_and(|(player, hooks)| {
        deny_break(
            hooks,
            player,
            &event.world,
            event.block_position,
            state,
            paired,
        )
    });
    let expected = guarded.is_some().then_some(state);
    let paired = paired.map(|(pos, state)| (Arc::clone(&event.world), pos, state));
    event.cancelled = denied;
    let mut event = server.plugin_manager.fire_blocking(server, event);
    event.cancelled |=
        denied || paired.is_some_and(|(world, pos, state)| world.get_block_state_id(&pos) != state);
    (event, expected)
}

pub(crate) fn cancel_block_break(
    hooks: &PumpkinSkyblockHooks,
    player: &Arc<Player>,
    world: &Arc<World>,
    position: BlockPos,
    state: BlockStateId,
) -> bool {
    deny_break(
        hooks,
        player,
        world,
        position,
        state,
        paired_break_state(world, position, state),
    )
}

fn deny_break(
    hooks: &PumpkinSkyblockHooks,
    player: &Arc<Player>,
    world: &Arc<World>,
    position: BlockPos,
    state: BlockStateId,
    paired: Option<(BlockPos, BlockStateId)>,
) -> bool {
    hooks
        .on_block_break(player, world, position, state)
        .is_cancelled()
        || paired.is_some_and(|(other, other_state)| {
            other_state.to_block_id() == state.to_block_id()
                && hooks
                    .on_block_break(player, world, other, other_state)
                    .is_cancelled()
        })
}

pub(crate) fn is_paired_block(block: &pumpkin_data::Block) -> bool {
    block.has_tag(&BlockTag::MINECRAFT_BEDS) || block.has_tag(&BlockTag::MINECRAFT_DOORS)
}

fn paired_break_state(
    world: &World,
    position: BlockPos,
    state: BlockStateId,
) -> Option<(BlockPos, BlockStateId)> {
    let block = state.to_block();
    let other_pos = if block.has_tag(&BlockTag::MINECRAFT_BEDS) {
        let props = WhiteBedLikeProperties::from_state_id(state);
        let facing = if props.part == BedPart::Head {
            props.facing.opposite()
        } else {
            props.facing
        };
        position.offset(facing.to_offset())
    } else if block.has_tag(&BlockTag::MINECRAFT_DOORS) {
        match OakDoorLikeProperties::from_state_id(state).half {
            DoubleBlockHalf::Upper => position.down(),
            DoubleBlockHalf::Lower => position.up(),
        }
    } else {
        return None;
    };
    Some((other_pos, world.get_block_state_id(&other_pos)))
}

pub(crate) fn allow_player_block_edit(
    world: &Arc<World>,
    player: Option<&Player>,
    target: BlockPos,
    placed_state: Option<BlockStateId>,
    removed_state: Option<BlockStateId>,
) -> bool {
    let Some(player) = player else {
        return true;
    };
    let Some(server) = world.server.upgrade() else {
        return true;
    };
    let Some(hooks) = server.skyblock_hooks.as_deref() else {
        return true;
    };
    let Some(player) = world.get_player_by_uuid(player.gameprofile.id) else {
        return false;
    };
    !placed_state.is_some_and(|state| cancel_block_place(hooks, &player, world, target, state))
        && !removed_state
            .is_some_and(|state| cancel_block_break(hooks, &player, world, target, state))
}

#[cfg(test)]
mod tests {
    use std::{
        sync::atomic::{AtomicUsize, Ordering},
        time::Duration,
    };

    use futures::future::BoxFuture;
    use pumpkin_config::{AdvancedConfiguration, BasicConfiguration, TelemetryConfig};
    use pumpkin_data::{
        Block, BlockStateId,
        block_properties::{DoubleBlockHalf, OakDoorLikeProperties},
    };
    use pumpkin_util::{
        GameMode,
        math::{position::BlockPos, vector2::Vector2, vector3::Vector3},
    };
    use pumpkin_world::{chunk::ChunkData, world::BlockFlags};
    use skyblock_hooks::{Cancellable, LifecycleFuture};
    use tokio::sync::Notify;
    use tokio_util::task::TaskTracker;

    use super::{Arc, BlockBreakEvent, Player, PumpkinHookContext, Server, SkyblockHooks, World};
    use crate::{
        PumpkinServer,
        data::VanillaData,
        plugin::{EventPriority, EventRwHandler},
    };

    struct UpdateDoorHalf {
        lower: BlockPos,
        upper_state: BlockStateId,
    }

    impl EventRwHandler<BlockBreakEvent> for UpdateDoorHalf {
        fn handle<'a>(
            &'a self,
            _: &'a Arc<Server>,
            event: &'a mut BlockBreakEvent,
        ) -> BoxFuture<'a, ()> {
            if event.block_position == self.lower {
                event.world.set_block_state(
                    &self.lower.up(),
                    self.upper_state,
                    BlockFlags::FORCE_STATE | BlockFlags::UPDATE_KNOWN_SHAPE,
                );
            }
            Box::pin(std::future::ready(()))
        }
    }

    struct ProtectGold;

    impl SkyblockHooks<PumpkinHookContext> for ProtectGold {
        fn on_block_break(
            &self,
            _player: &Arc<Player>,
            _world: &Arc<World>,
            _position: BlockPos,
            state: BlockStateId,
        ) -> Cancellable {
            if state == Block::GOLD_BLOCK.default_state.id {
                Cancellable::Cancel
            } else {
                Cancellable::Allow
            }
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn skyblock_break_hook_preserves_protected_block()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let basic = BasicConfiguration {
            default_level_name: folder.path().to_string_lossy().into_owned(),
            allow_nether: false,
            allow_end: false,
            spawn_protection: 0,
            ..Default::default()
        };
        let mut advanced = AdvancedConfiguration::default();
        advanced.networking.java.online_mode = false;
        advanced.networking.bedrock.enabled = false;
        let server = Server::new_with_skyblock_hooks(
            basic,
            advanced,
            TelemetryConfig::default(),
            VanillaData::default(),
            Vec::new(),
            Some(Arc::new(ProtectGold)),
        )
        .await?;
        let world = server
            .worlds
            .load()
            .first()
            .cloned()
            .ok_or("missing overworld")?;
        world
            .level
            .loaded_chunks
            .insert(Vector2::new(0, 0), ChunkData::empty_sync(0, 0));
        let simulated = server
            .spawn_simulated_player(
                &world,
                "SkyblockTest",
                Vector3::new(2.5, 64.0, 2.5),
                GameMode::Creative,
            )
            .await?;
        let player = simulated.player();
        let position = BlockPos::new(3, 64, 2);
        let flags = BlockFlags::NOTIFY_ALL | BlockFlags::SKIP_DROPS;
        world.set_block_state(&position, Block::GOLD_BLOCK.default_state.id, flags);
        let denied = world.break_block(&position, Some(player), flags);
        let after_denial = world.get_block_state_id(&position);
        world.set_block_state(&position, Block::STONE.default_state.id, flags);
        let permitted = world.break_block(&position, Some(player), flags);
        let after_break = world.get_block_state_id(&position);

        let lower = BlockPos::new(4, 64, 4);
        let setup_flags = BlockFlags::FORCE_STATE | BlockFlags::UPDATE_KNOWN_SHAPE;
        world.set_block_state(&lower.down(), Block::STONE.default_state.id, setup_flags);
        let mut door = OakDoorLikeProperties::default(&Block::OAK_DOOR);
        door.half = DoubleBlockHalf::Lower;
        door.open = false;
        let expected_lower = door.to_state_id(&Block::OAK_DOOR);
        world.set_block_state(&lower, expected_lower, setup_flags);
        door.half = DoubleBlockHalf::Upper;
        world.set_block_state(&lower.up(), door.to_state_id(&Block::OAK_DOOR), setup_flags);
        door.open = true;
        let updated_upper = door.to_state_id(&Block::OAK_DOOR);
        server
            .plugin_manager
            .register_blocking::<BlockBreakEvent, _>(
                Arc::new(UpdateDoorHalf {
                    lower,
                    upper_state: updated_upper,
                }),
                EventPriority::Normal,
                None,
            );
        let paired_break = world.break_block(&lower, Some(player), flags);
        assert!(paired_break.is_none());
        assert_eq!(world.get_block_state_id(&lower), expected_lower);
        assert_eq!(world.get_block_state_id(&lower.up()), updated_upper);

        simulated.disconnect().await?;
        server.stop();
        server.shutdown().await;

        assert!(denied.is_none());
        assert_eq!(after_denial, Block::GOLD_BLOCK.default_state.id);
        assert!(permitted.is_some());
        assert_eq!(after_break, Block::AIR.default_state.id);
        Ok(())
    }

    #[derive(Default)]
    struct PausedShutdown {
        calls: AtomicUsize,
        entered: Notify,
        finish: Notify,
    }

    impl SkyblockHooks<PumpkinHookContext> for PausedShutdown {
        fn on_server_shutdown<'a>(&'a self, _server: &'a Arc<Server>) -> LifecycleFuture<'a> {
            Box::pin(async {
                self.calls.fetch_add(1, Ordering::Relaxed);
                self.entered.notify_one();
                self.finish.notified().await;
            })
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn skyblock_shutdown_drains_listener_and_survives_cancelled_waiter()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let basic = BasicConfiguration {
            default_level_name: folder.path().to_string_lossy().into_owned(),
            allow_nether: false,
            allow_end: false,
            ..Default::default()
        };
        let mut advanced = AdvancedConfiguration::default();
        advanced.networking.java.enabled = false;
        advanced.networking.java.online_mode = false;
        advanced.networking.bedrock.enabled = false;
        let hooks = Arc::new(PausedShutdown::default());
        let server = Arc::new(
            PumpkinServer::new_with_skyblock_hooks(
                basic,
                advanced,
                TelemetryConfig::default(),
                VanillaData::default(),
                Vec::new(),
                false,
                Some(hooks.clone()),
            )
            .await?,
        );

        let listener = server.listener_activity.token();
        let first = tokio::spawn({
            let server = server.clone();
            async move {
                server.shutdown(&TaskTracker::new()).await;
            }
        });
        let timeout = Duration::from_secs(10);
        tokio::time::timeout(timeout, server.server.stop_token.cancelled()).await?;
        let mut ticker = server.ticker_stopped.clone();
        tokio::time::timeout(timeout, ticker.wait_for(|stopped| *stopped)).await??;
        assert!(
            tokio::time::timeout(Duration::from_millis(150), hooks.entered.notified())
                .await
                .is_err()
        );
        let custom_tracker = TaskTracker::new();
        let stop_connection = Arc::new(Notify::new());
        server.track_connection_task(&custom_tracker, {
            let stop_connection = stop_connection.clone();
            async move {
                stop_connection.notified().await;
            }
        });
        drop(listener);
        assert!(
            tokio::time::timeout(Duration::from_millis(150), hooks.entered.notified())
                .await
                .is_err()
        );
        stop_connection.notify_one();
        tokio::time::timeout(timeout, hooks.entered.notified()).await?;
        first.abort();
        let _ = first.await;
        hooks.finish.notify_one();
        tokio::time::timeout(timeout, server.shutdown(&custom_tracker)).await?;
        assert!(custom_tracker.is_closed());
        assert_eq!(hooks.calls.load(Ordering::Relaxed), 1);
        Ok(())
    }
}
