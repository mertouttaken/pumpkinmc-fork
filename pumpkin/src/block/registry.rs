use crate::block::pumpkin_block::{BlockMetadata, PumpkinBlock};
use crate::entity::player::Player;
use crate::server::Server;
use crate::world::{BlockFlags, World};
use pumpkin_data::block::{Block, BlockState, HorizontalFacing};
use pumpkin_inventory::OpenContainer;
use pumpkin_protocol::server::play::SUseItemOn;
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::block::BlockDirection;
use std::sync::Arc;

pub enum BlockActionResult {
    /// Allow other actions to be executed
    Continue,
    /// Block other actions
    Consume,
}

#[derive(Clone, Copy)]
pub(crate) struct RandomTickTarget {
    pub block_id: u16,
    pub handler: bool,
    pub extra: bool,
}

#[derive(Default)]
pub struct BlockRegistry {
    by_id: Vec<Option<Arc<dyn PumpkinBlock>>>,
    random_tick_by_id: Vec<bool>,
    random_tick_states: std::sync::OnceLock<Box<[Option<RandomTickTarget>]>>,
    redstone_by_id: Vec<bool>,
}

impl BlockRegistry {
    // Derived from this registry's handlers, including any replacements.
    pub(crate) fn random_tick_targets(&self) -> &[Option<RandomTickTarget>] {
        self.random_tick_states.get_or_init(|| {
            let mut targets = Vec::new();
            for block in (0..=u16::MAX).filter_map(Block::from_id) {
                let handler = self.has_random_tick(block.id);
                let extra = block.name.contains("copper")
                    || matches!(block.name, "bee_nest" | "beehive" | "conduit");
                if !handler && !extra {
                    continue;
                }
                let target = RandomTickTarget {
                    block_id: block.id,
                    handler,
                    extra,
                };
                for state in block.states {
                    let idx = usize::from(state.id);
                    if idx >= targets.len() {
                        targets.resize(idx + 1, None);
                    }
                    targets[idx] = Some(target);
                }
            }
            targets.into_boxed_slice()
        })
    }

    pub fn register<T: PumpkinBlock + BlockMetadata + 'static>(&mut self, block: T) {
        let has_random_tick = block.has_random_tick();
        let can_emit_redstone = block.can_emit_redstone_power();
        let block_id = (block.namespace() == "minecraft")
            .then(|| Block::from_registry_key(block.id()).map(|b| b.id))
            .flatten();
        let handler: Arc<dyn PumpkinBlock> = Arc::new(block);
        if let Some(id) = block_id {
            self.random_tick_states.take();
            let idx = usize::from(id);
            if idx >= self.by_id.len() {
                self.by_id.resize(idx + 1, None);
                self.random_tick_by_id.resize(idx + 1, false);
                self.redstone_by_id.resize(idx + 1, false);
            }
            self.by_id[idx] = Some(handler);
            self.random_tick_by_id[idx] = has_random_tick;
            self.redstone_by_id[idx] = can_emit_redstone;
        }
    }

    #[inline]
    #[must_use]
    pub fn has_random_tick(&self, block_id: u16) -> bool {
        self.random_tick_by_id
            .get(usize::from(block_id))
            .copied()
            .unwrap_or(false)
    }

    #[inline]
    #[must_use]
    pub fn can_emit_redstone(&self, block_id: u16) -> bool {
        self.redstone_by_id
            .get(usize::from(block_id))
            .copied()
            .unwrap_or(false)
    }

    pub async fn on_use(
        &self,
        block: &Block,
        player: &Player,
        location: BlockPos,
        server: &Server,
        world: &Arc<World>,
    ) {
        let pumpkin_block = self.get_pumpkin_block(block);
        if let Some(pumpkin_block) = pumpkin_block {
            pumpkin_block
                .normal_use(block, player, location, server, world)
                .await;
        }
    }

    pub async fn explode(&self, block: &Block, world: &Arc<World>, location: BlockPos) {
        let pumpkin_block = self.get_pumpkin_block(block);
        if let Some(pumpkin_block) = pumpkin_block {
            pumpkin_block.explode(block, world, location).await;
        }
    }

    pub async fn use_with_item(
        &self,
        block: &Block,
        player: &Player,
        location: BlockPos,
        stack: &pumpkin_world::item::ItemStack,
        server: &Server,
        world: &Arc<World>,
    ) -> BlockActionResult {
        if block.id == Block::JUKEBOX.id {
            return super::blocks::jukebox::JukeboxBlock
                .use_stack(block, location, stack, world, player)
                .await;
        }
        let pumpkin_block = self.get_pumpkin_block(block);
        if let Some(pumpkin_block) = pumpkin_block {
            return pumpkin_block
                .use_with_item(block, player, location, &stack.item, server, world)
                .await;
        }
        BlockActionResult::Continue
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn on_place(
        &self,
        server: &Server,
        world: &World,
        block: &Block,
        face: &BlockDirection,
        block_pos: &BlockPos,
        use_item_on: &SUseItemOn,
        player_direction: &HorizontalFacing,
        other: bool,
    ) -> u16 {
        let pumpkin_block = self.get_pumpkin_block(block);
        if let Some(pumpkin_block) = pumpkin_block {
            return pumpkin_block
                .on_place(
                    server,
                    world,
                    block,
                    face,
                    block_pos,
                    use_item_on,
                    player_direction,
                    other,
                )
                .await;
        }
        block.default_state_id
    }

    pub async fn can_place_at(&self, world: &World, block: &Block, block_pos: &BlockPos) -> bool {
        let pumpkin_block = self.get_pumpkin_block(block);
        if let Some(pumpkin_block) = pumpkin_block {
            return pumpkin_block.can_place_at(world, block_pos).await;
        }
        true
    }

    pub async fn on_placed(
        &self,
        world: &Arc<World>,
        block: &Block,
        state_id: u16,
        block_pos: &BlockPos,
        old_state_id: u16,
        notify: bool,
    ) {
        let pumpkin_block = self.get_pumpkin_block(block);
        if let Some(pumpkin_block) = pumpkin_block {
            pumpkin_block
                .placed(world, block, state_id, block_pos, old_state_id, notify)
                .await;
        }
    }

    pub async fn broken(
        &self,
        world: Arc<World>,
        block: &Block,
        player: &Player,
        location: BlockPos,
        server: &Server,
        state: BlockState,
    ) {
        let pumpkin_block = self.get_pumpkin_block(block);
        if let Some(pumpkin_block) = pumpkin_block {
            pumpkin_block
                .broken(block, player, location, server, world.clone(), state)
                .await;
        }
    }

    pub async fn close(
        &self,
        block: &Block,
        player: &Player,
        location: BlockPos,
        server: &Server,
        container: &mut OpenContainer,
    ) {
        let pumpkin_block = self.get_pumpkin_block(block);
        if let Some(pumpkin_block) = pumpkin_block {
            pumpkin_block
                .close(block, player, location, server, container)
                .await;
        }
    }

    pub async fn on_state_replaced(
        &self,
        world: &Arc<World>,
        block: &Block,
        location: BlockPos,
        old_state_id: u16,
        moved: bool,
    ) {
        let pumpkin_block = self.get_pumpkin_block(block);
        if let Some(pumpkin_block) = pumpkin_block {
            pumpkin_block
                .on_state_replaced(world, block, location, old_state_id, moved)
                .await;
        }
    }

    /// Updates state of all neighbors of the block
    pub async fn post_process_state(
        &self,
        world: &Arc<World>,
        location: &BlockPos,
        block: &Block,
        flags: BlockFlags,
    ) {
        let state = world.get_block_state(location).await.unwrap();
        for direction in BlockDirection::all() {
            let neighbor_pos = location.offset(direction.to_offset());
            let neighbor_state = world.get_block_state(&neighbor_pos).await.unwrap();
            let pumpkin_block = self.get_pumpkin_block(block);
            if let Some(pumpkin_block) = pumpkin_block {
                let new_state = pumpkin_block
                    .get_state_for_neighbor_update(
                        world,
                        block,
                        state.id,
                        location,
                        &direction.opposite(),
                        &neighbor_pos,
                        neighbor_state.id,
                    )
                    .await;
                world.set_block_state(&neighbor_pos, new_state, flags).await;
            }
        }
    }

    pub async fn prepare(
        &self,
        world: &Arc<World>,
        block_pos: &BlockPos,
        block: &Block,
        state_id: u16,
        flags: BlockFlags,
    ) {
        let pumpkin_block = self.get_pumpkin_block(block);
        if let Some(pumpkin_block) = pumpkin_block {
            pumpkin_block
                .prepare(world, block_pos, block, state_id, flags)
                .await;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn get_state_for_neighbor_update(
        &self,
        world: &World,
        block: &Block,
        state: u16,
        block_pos: &BlockPos,
        direction: &BlockDirection,
        neighbor_pos: &BlockPos,
        neighbor_state: u16,
    ) -> u16 {
        let pumpkin_block = self.get_pumpkin_block(block);
        if let Some(pumpkin_block) = pumpkin_block {
            return pumpkin_block
                .get_state_for_neighbor_update(
                    world,
                    block,
                    state,
                    block_pos,
                    direction,
                    neighbor_pos,
                    neighbor_state,
                )
                .await;
        }
        if direction.is_horizontal()
            || block.name == "rail"
            || *direction == BlockDirection::Up && block.name.ends_with("_wall")
        {
            return super::fixtures::direction::connected(world, block, state, *block_pos).await;
        }
        state
    }

    pub async fn update_neighbors(
        &self,
        world: &Arc<World>,
        block_pos: &BlockPos,
        _block: &Block,
        flags: BlockFlags,
    ) {
        for direction in BlockDirection::abstract_block_update_order() {
            let pos = block_pos.offset(direction.to_offset());

            Box::pin(world.replace_with_state_for_neighbor_update(
                &pos,
                &direction.opposite(),
                flags,
            ))
            .await;
        }
    }

    pub async fn on_neighbor_update(
        &self,
        world: &Arc<World>,
        block: &Block,
        block_pos: &BlockPos,
        source_block: &Block,
        notify: bool,
    ) {
        let pumpkin_block = self.get_pumpkin_block(block);
        if let Some(pumpkin_block) = pumpkin_block {
            pumpkin_block
                .on_neighbor_update(world, block, block_pos, source_block, notify)
                .await;
        }
    }

    #[inline]
    #[must_use]
    pub fn get_pumpkin_block(&self, block: &Block) -> Option<&Arc<dyn PumpkinBlock>> {
        self.by_id
            .get(usize::from(block.id))
            .and_then(Option::as_ref)
    }

    pub async fn emits_redstone_power(
        &self,
        block: &Block,
        state: &BlockState,
        direction: &BlockDirection,
    ) -> bool {
        if !self.can_emit_redstone(block.id) {
            return false;
        }
        let pumpkin_block = self.get_pumpkin_block(block);
        if let Some(pumpkin_block) = pumpkin_block {
            return pumpkin_block
                .emits_redstone_power(block, state, direction)
                .await;
        }
        false
    }

    pub async fn get_weak_redstone_power(
        &self,
        block: &Block,
        world: &World,
        block_pos: &BlockPos,
        state: &BlockState,
        direction: &BlockDirection,
    ) -> u8 {
        if !self.can_emit_redstone(block.id) {
            return 0;
        }
        let pumpkin_block = self.get_pumpkin_block(block);
        if let Some(pumpkin_block) = pumpkin_block {
            return pumpkin_block
                .get_weak_redstone_power(block, world, block_pos, state, direction)
                .await;
        }
        0
    }

    pub async fn get_strong_redstone_power(
        &self,
        block: &Block,
        world: &World,
        block_pos: &BlockPos,
        state: &BlockState,
        direction: &BlockDirection,
    ) -> u8 {
        if !self.can_emit_redstone(block.id) {
            return 0;
        }
        let pumpkin_block = self.get_pumpkin_block(block);
        if let Some(pumpkin_block) = pumpkin_block {
            return pumpkin_block
                .get_strong_redstone_power(block, world, block_pos, state, direction)
                .await;
        }
        0
    }
}
