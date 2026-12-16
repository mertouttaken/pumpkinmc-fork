use std::sync::Arc;

use async_trait::async_trait;
use pumpkin_data::{
    block::Block,
    sound::{Sound, SoundCategory},
};
use pumpkin_util::math::position::BlockPos;

use crate::{
    block::{
        fixtures::{prop, state},
        pumpkin_block::{BlockMetadata, PumpkinBlock},
        registry::BlockRegistry,
    },
    world::{BlockFlags, World},
};

use super::block_receives_redstone_power;

const COPPER_BULBS: &[&str] = &[
    "copper_bulb",
    "exposed_copper_bulb",
    "weathered_copper_bulb",
    "oxidized_copper_bulb",
    "waxed_copper_bulb",
    "waxed_exposed_copper_bulb",
    "waxed_weathered_copper_bulb",
    "waxed_oxidized_copper_bulb",
];

pub struct CopperBulbBlock(pub &'static str);

impl BlockMetadata for CopperBulbBlock {
    fn namespace(&self) -> &'static str {
        "minecraft"
    }

    fn id(&self) -> &'static str {
        self.0
    }
}

pub fn register_copper_bulbs(registry: &mut BlockRegistry) {
    for &name in COPPER_BULBS {
        registry.register(CopperBulbBlock(name));
    }
}

async fn update_bulb(world: &Arc<World>, block: &Block, pos: &BlockPos) {
    if !pumpkin_config::advanced_config()
        .redstone
        .copper_bulb_enabled
    {
        return;
    }
    let Ok((cur_block, cur_state)) = world.get_block_and_block_state(pos).await else {
        return;
    };
    if cur_block.id != block.id {
        return;
    }
    let powered = block_receives_redstone_power(world, pos).await;
    let was_powered = prop(&cur_block, cur_state.id, "powered") == "true";
    let was_lit = prop(&cur_block, cur_state.id, "lit") == "true";

    if powered == was_powered {
        return;
    }
    let next_lit = if powered && !was_powered {
        !was_lit
    } else {
        was_lit
    };
    let next = state(
        &cur_block,
        cur_state.id,
        &[
            ("powered", if powered { "true" } else { "false" }),
            ("lit", if next_lit { "true" } else { "false" }),
        ],
    );
    world
        .set_block_state(pos, next, BlockFlags::NOTIFY_ALL)
        .await;
    if next_lit != was_lit {
        world
            .play_block_sound(
                if next_lit {
                    Sound::BlockCopperBulbTurnOn
                } else {
                    Sound::BlockCopperBulbTurnOff
                },
                SoundCategory::Blocks,
                *pos,
            )
            .await;
        world.update_comparators(pos).await;
    }
}

#[async_trait]
impl PumpkinBlock for CopperBulbBlock {
    async fn placed(
        &self,
        world: &Arc<World>,
        block: &Block,
        _state_id: u16,
        pos: &BlockPos,
        _old_state_id: u16,
        _notify: bool,
    ) {
        update_bulb(world, block, pos).await;
    }

    async fn on_neighbor_update(
        &self,
        world: &Arc<World>,
        block: &Block,
        pos: &BlockPos,
        _source_block: &Block,
        _notify: bool,
    ) {
        update_bulb(world, block, pos).await;
    }
}
