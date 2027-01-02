use std::sync::Arc;

use async_trait::async_trait;
use pumpkin_data::{
    block::{Block, BlockState},
    sound::{Sound, SoundCategory},
};
use pumpkin_registry::DimensionType;
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::{block::BlockDirection, chunk::TickPriority};

use crate::{
    block::{
        pumpkin_block::{BlockMetadata, PumpkinBlock},
        registry::BlockRegistry,
    },
    world::{BlockFlags, World},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum FluidKind {
    Water,
    Lava,
}

impl FluidKind {
    fn block(self) -> &'static Block {
        match self {
            Self::Water => &Block::WATER,
            Self::Lava => &Block::LAVA,
        }
    }

    fn base_state_id(self) -> u16 {
        self.block().default_state_id
    }

    fn tick_delay(self, world: &World) -> u16 {
        match self {
            Self::Water => 5,
            Self::Lava => {
                if matches!(world.dimension_type, DimensionType::TheNether) {
                    10
                } else {
                    30
                }
            }
        }
    }

    fn drop_off(self, world: &World) -> u8 {
        match self {
            Self::Water => 1,
            Self::Lava => {
                if matches!(world.dimension_type, DimensionType::TheNether) {
                    1
                } else {
                    2
                }
            }
        }
    }

    fn level(self, state_id: u16) -> Option<u8> {
        let base = self.base_state_id();
        if state_id >= base && state_id < base + 16 {
            Some((state_id - base) as u8)
        } else {
            None
        }
    }

    fn state_with_level(self, level: u8) -> u16 {
        self.base_state_id() + u16::from(level.min(15))
    }
}

fn can_fluid_replace(kind: FluidKind, block: &Block, state: &BlockState) -> bool {
    if block.id == kind.block().id {
        return false;
    }
    if state.air {
        return true;
    }
    if state.is_liquid {
        return false;
    }
    state.replaceable
        || matches!(
            block.name,
            "torch"
                | "wall_torch"
                | "soul_torch"
                | "soul_wall_torch"
                | "redstone_torch"
                | "redstone_wall_torch"
                | "redstone_wire"
                | "snow"
                | "short_grass"
                | "tall_grass"
                | "fern"
                | "dead_bush"
        )
}

async fn fizz(world: &World, pos: BlockPos) {
    world
        .play_block_sound(Sound::BlockLavaExtinguish, SoundCategory::Blocks, pos)
        .await;
}

/// Handles vanilla Water <-> Lava reactions. Returns `true` if `pos` itself was replaced.
async fn react_with_other_fluid(
    world: &Arc<World>,
    pos: BlockPos,
    kind: FluidKind,
    level: u8,
) -> bool {
    match kind {
        FluidKind::Lava => {
            for dir in [
                BlockDirection::Up,
                BlockDirection::North,
                BlockDirection::South,
                BlockDirection::East,
                BlockDirection::West,
            ] {
                if world
                    .get_block(&pos.offset(dir.to_offset()))
                    .await
                    .is_ok_and(|b| b.id == Block::WATER.id)
                {
                    let target = if level == 0 {
                        Block::OBSIDIAN.default_state_id
                    } else {
                        Block::COBBLESTONE.default_state_id
                    };
                    world
                        .set_block_state(&pos, target, BlockFlags::NOTIFY_ALL)
                        .await;
                    fizz(world, pos).await;
                    return true;
                }
            }
            false
        }
        FluidKind::Water => {
            let below = pos.down();
            if let Ok((b, s)) = world.get_block_and_block_state(&below).await
                && b.id == Block::LAVA.id
            {
                let lava_lvl = FluidKind::Lava.level(s.id).unwrap_or(1);
                let target = if lava_lvl == 0 {
                    Block::OBSIDIAN.default_state_id
                } else {
                    Block::STONE.default_state_id
                };
                world
                    .set_block_state(&below, target, BlockFlags::NOTIFY_ALL)
                    .await;
                fizz(world, below).await;
            }
            for dir in BlockDirection::horizontal() {
                let side_pos = pos.offset(dir.to_offset());
                if let Ok((b, s)) = world.get_block_and_block_state(&side_pos).await
                    && b.id == Block::LAVA.id
                {
                    let lava_lvl = FluidKind::Lava.level(s.id).unwrap_or(1);
                    let target = if lava_lvl == 0 {
                        Block::OBSIDIAN.default_state_id
                    } else {
                        Block::COBBLESTONE.default_state_id
                    };
                    world
                        .set_block_state(&side_pos, target, BlockFlags::NOTIFY_ALL)
                        .await;
                    fizz(world, side_pos).await;
                }
            }
            false
        }
    }
}

async fn schedule_fluid(world: &World, kind: FluidKind, pos: BlockPos) {
    let block = kind.block();
    if !world.is_block_tick_scheduled(&pos, block).await {
        world
            .schedule_block_tick(block, pos, kind.tick_delay(world), TickPriority::Normal)
            .await;
    }
}

async fn tick_fluid(world: &Arc<World>, kind: FluidKind, pos: BlockPos) {
    let phys = &pumpkin_config::advanced_config().world_physics;
    if !phys.fluid_flow_enabled {
        return;
    }
    let Ok((current_block, current_state)) = world.get_block_and_block_state(&pos).await else {
        return;
    };
    if current_block.id != kind.block().id {
        return;
    }
    let Some(mut level) = kind.level(current_state.id) else {
        return;
    };

    if phys.lava_water_reactions && react_with_other_fluid(world, pos, kind, level).await {
        return;
    }

    let step = kind.drop_off(world);

    // Non-source fluid recomputes its level from above/neighbors and drains if disconnected.
    if level > 0 {
        let mut source_neighbors = 0u8;
        let mut best_horizontal = 8u8;

        for dir in BlockDirection::horizontal() {
            if let Ok((b, s)) = world
                .get_block_and_block_state(&pos.offset(dir.to_offset()))
                .await
            {
                if b.id == kind.block().id
                    && let Some(n_lvl) = kind.level(s.id)
                {
                    if n_lvl == 0 {
                        source_neighbors += 1;
                        best_horizontal = 0;
                    } else if n_lvl >= 8 {
                        best_horizontal = 0;
                    } else if n_lvl < best_horizontal {
                        best_horizontal = n_lvl;
                    }
                } else if kind == FluidKind::Water
                    && crate::block::fixtures::prop(&b, s.id, "waterlogged") == "true"
                {
                    source_neighbors += 1;
                    best_horizontal = 0;
                }
            }
        }

        let same_above = world
            .get_block(&pos.up())
            .await
            .is_ok_and(|b| b.id == kind.block().id);

        let new_level = if source_neighbors >= 2 && {
            let rules = world.gamerules.read().unwrap_or_else(|e| e.into_inner());
            match kind {
                FluidKind::Water => phys.infinite_water_sources && rules.water_source_conversion,
                FluidKind::Lava => rules.lava_source_conversion,
            }
        } {
            // Source conversion requires solid support or a source of the same fluid.
            let supported = world
                .get_block_and_block_state(&pos.down())
                .await
                .is_ok_and(|(b, s)| {
                    s.is_solid || (b.id == kind.block().id && kind.level(s.id) == Some(0))
                });
            if supported {
                Some(0u8)
            } else if same_above {
                Some(8u8)
            } else {
                let candidate = best_horizontal.saturating_add(step);
                (candidate <= 7).then_some(candidate)
            }
        } else if same_above {
            Some(8u8)
        } else {
            let candidate = best_horizontal.saturating_add(step);
            (candidate <= 7).then_some(candidate)
        };

        match new_level {
            None => {
                world
                    .set_block_state(&pos, Block::AIR.default_state_id, BlockFlags::NOTIFY_ALL)
                    .await;
                return;
            }
            Some(next) if next != level => {
                level = next;
                world
                    .set_block_state(&pos, kind.state_with_level(level), BlockFlags::NOTIFY_ALL)
                    .await;
                schedule_fluid(world, kind, pos).await;
            }
            Some(_) => {}
        }
    }

    // 1. Flow downward.
    let mut flowed_down = false;
    if pos.0.y > -64 {
        let below = pos.down();
        if let Ok((b, s)) = world.get_block_and_block_state(&below).await {
            if kind == FluidKind::Water && b.id == Block::LAVA.id {
                let lava_lvl = FluidKind::Lava.level(s.id).unwrap_or(1);
                let target = if lava_lvl == 0 {
                    Block::OBSIDIAN.default_state_id
                } else {
                    Block::STONE.default_state_id
                };
                world
                    .set_block_state(&below, target, BlockFlags::NOTIFY_ALL)
                    .await;
                fizz(world, below).await;
            } else if kind == FluidKind::Lava && b.id == Block::WATER.id {
                world
                    .set_block_state(
                        &below,
                        Block::STONE.default_state_id,
                        BlockFlags::NOTIFY_ALL,
                    )
                    .await;
                fizz(world, below).await;
            } else if can_fluid_replace(kind, &b, &s) {
                if world
                    .replace_block_state(
                        &below,
                        s.id,
                        kind.state_with_level(8),
                        BlockFlags::NOTIFY_ALL,
                    )
                    .await
                {
                    if kind == FluidKind::Water
                        && !s.air
                        && !s.is_liquid
                        && world
                            .gamerules
                            .read()
                            .unwrap_or_else(|e| e.into_inner())
                            .do_tile_drops
                    {
                        crate::block::drop_loot(world, &b, &below, false, s.id).await;
                    }
                    schedule_fluid(world, kind, below).await;
                    flowed_down = true;
                }
            } else if b.id == kind.block().id {
                if let Some(b_lvl) = kind.level(s.id)
                    && b_lvl > 0
                    && b_lvl < 8
                {
                    world
                        .set_block_state(&below, kind.state_with_level(8), BlockFlags::NOTIFY_ALL)
                        .await;
                    schedule_fluid(world, kind, below).await;
                }
                flowed_down = true;
            }
        }
    }

    // 2. Spread horizontally if this is a source block or supported below (not falling in mid-air).
    if level == 0 || !flowed_down {
        let next_level = if level == 0 || level >= 8 {
            step
        } else {
            level.saturating_add(step)
        };
        if next_level <= 7 {
            for dir in BlockDirection::horizontal() {
                let side_pos = pos.offset(dir.to_offset());
                let Ok((b, s)) = world.get_block_and_block_state(&side_pos).await else {
                    continue;
                };
                if can_fluid_replace(kind, &b, &s) {
                    if world
                        .replace_block_state(
                            &side_pos,
                            s.id,
                            kind.state_with_level(next_level),
                            BlockFlags::NOTIFY_ALL,
                        )
                        .await
                    {
                        if kind == FluidKind::Water
                            && !s.air
                            && !s.is_liquid
                            && world
                                .gamerules
                                .read()
                                .unwrap_or_else(|e| e.into_inner())
                                .do_tile_drops
                        {
                            crate::block::drop_loot(world, &b, &side_pos, false, s.id).await;
                        }
                        schedule_fluid(world, kind, side_pos).await;
                    }
                } else if b.id == kind.block().id
                    && let Some(side_lvl) = kind.level(s.id)
                    && side_lvl > next_level
                    && side_lvl < 8
                {
                    world
                        .set_block_state(
                            &side_pos,
                            kind.state_with_level(next_level),
                            BlockFlags::NOTIFY_ALL,
                        )
                        .await;
                    schedule_fluid(world, kind, side_pos).await;
                }
            }
        }
    }
}

pub struct FluidBlock {
    id: &'static str,
    kind: FluidKind,
}

impl BlockMetadata for FluidBlock {
    fn namespace(&self) -> &'static str {
        "minecraft"
    }

    fn id(&self) -> &'static str {
        self.id
    }
}

#[async_trait]
impl PumpkinBlock for FluidBlock {
    async fn placed(
        &self,
        world: &Arc<World>,
        _block: &Block,
        state_id: u16,
        block_pos: &BlockPos,
        _old_state_id: u16,
        _notify: bool,
    ) {
        let level = self.kind.level(state_id).unwrap_or(0);
        if !react_with_other_fluid(world, *block_pos, self.kind, level).await {
            schedule_fluid(world, self.kind, *block_pos).await;
        }
    }

    async fn on_neighbor_update(
        &self,
        world: &Arc<World>,
        _block: &Block,
        block_pos: &BlockPos,
        _source_block: &Block,
        _notify: bool,
    ) {
        let Ok(state) = world.get_block_state(block_pos).await else {
            return;
        };
        let level = self.kind.level(state.id).unwrap_or(0);
        if !react_with_other_fluid(world, *block_pos, self.kind, level).await {
            schedule_fluid(world, self.kind, *block_pos).await;
        }
    }

    async fn on_scheduled_tick(&self, world: &Arc<World>, _block: &Block, block_pos: &BlockPos) {
        tick_fluid(world, self.kind, *block_pos).await;
    }
}

pub fn register_fluid_blocks(manager: &mut BlockRegistry) {
    manager.register(FluidBlock {
        id: "water",
        kind: FluidKind::Water,
    });
    manager.register(FluidBlock {
        id: "lava",
        kind: FluidKind::Lava,
    });
}

/// Spreads water outward from a freshly waterlogged block (e.g., slab/stair/fence).
pub async fn spread_from_waterlogged(world: &Arc<World>, pos: BlockPos) {
    if !pumpkin_config::advanced_config()
        .world_physics
        .fluid_flow_enabled
    {
        return;
    }
    let below = pos.down();
    if let Ok((b, s)) = world.get_block_and_block_state(&below).await
        && can_fluid_replace(FluidKind::Water, &b, &s)
    {
        world
            .set_block_state(
                &below,
                FluidKind::Water.state_with_level(8),
                BlockFlags::NOTIFY_ALL,
            )
            .await;
    }
    for dir in BlockDirection::horizontal() {
        let side = pos.offset(dir.to_offset());
        if let Ok((b, s)) = world.get_block_and_block_state(&side).await
            && can_fluid_replace(FluidKind::Water, &b, &s)
        {
            world
                .set_block_state(
                    &side,
                    FluidKind::Water.state_with_level(1),
                    BlockFlags::NOTIFY_ALL,
                )
                .await;
        }
    }
}
