use std::{collections::HashMap, sync::Arc};

use crate::entity::ai::path::loaded_state;
use async_trait::async_trait;
use pumpkin_data::block::Block;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::{block::BlockDirection, chunk::TickPriority};
use rand::Rng;

use crate::{
    block::{
        fixtures::{prop, state},
        pumpkin_block::{BlockMetadata, PumpkinBlock},
        registry::BlockRegistry,
    },
    world::{BlockFlags, World},
};

pub(super) const FARMLAND_CROPS: &[&str] = &[
    "wheat",
    "torchflower_crop",
    "pitcher_crop",
    "carrots",
    "potatoes",
    "beetroots",
    "melon_stem",
    "pumpkin_stem",
    "attached_pumpkin_stem",
    "attached_melon_stem",
];

const SAPLINGS: &[&str] = &[
    "oak_sapling",
    "spruce_sapling",
    "birch_sapling",
    "jungle_sapling",
    "acacia_sapling",
    "dark_oak_sapling",
    "cherry_sapling",
    "pale_oak_sapling",
    "mangrove_propagule",
];

const OTHER_GROWABLES: &[&str] = &[
    "cactus",
    "bamboo",
    "bamboo_sapling",
    "kelp",
    "kelp_plant",
    "sweet_berry_bush",
    "cocoa",
    "nether_wart",
];

pub struct CropBlock(pub &'static str);

impl BlockMetadata for CropBlock {
    fn namespace(&self) -> &'static str {
        "minecraft"
    }

    fn id(&self) -> &'static str {
        self.0
    }
}

pub fn register_crop_blocks(registry: &mut BlockRegistry) {
    for &name in FARMLAND_CROPS {
        registry.register(CropBlock(name));
    }
    for &name in SAPLINGS {
        registry.register(CropBlock(name));
    }
    for &name in OTHER_GROWABLES {
        registry.register(CropBlock(name));
    }
}

pub(crate) fn cocoa_support(block: &Block) -> bool {
    matches!(
        block.name,
        "jungle_log" | "jungle_wood" | "stripped_jungle_log" | "stripped_jungle_wood"
    )
}

async fn can_crop_survive(world: &World, name: &str, pos: &BlockPos) -> bool {
    let Ok((below, below_state)) = world.get_block_and_block_state(&pos.down()).await else {
        return false;
    };
    if name == "pitcher_crop" && below.id == Block::PITCHER_CROP.id {
        let Some(here) = loaded_state(world, *pos).await else {
            return false;
        };
        return Block::from_state_id(here).is_some_and(|v| v.id == below.id)
            && prop(&below, here, "half") == "upper"
            && prop(&below, below_state.id, "half") == "lower"
            && prop(&below, below_state.id, "age") == prop(&below, here, "age");
    }
    if FARMLAND_CROPS.contains(&name) {
        return below.name == "farmland";
    }
    if name == "mangrove_propagule" {
        if let Some(id) = loaded_state(world, *pos).await
            && Block::from_state_id(id).is_some_and(|b| b.name == name)
            && prop(&Block::MANGROVE_PROPAGULE, id, "hanging") == "true"
        {
            return loaded_state(world, pos.up())
                .await
                .and_then(Block::from_state_id)
                .is_some_and(|b| b.name == "mangrove_leaves");
        }
        if below.name == "clay" {
            return true;
        }
    }
    if SAPLINGS.contains(&name) || name == "sweet_berry_bush" {
        return matches!(
            below.name,
            "grass_block"
                | "dirt"
                | "coarse_dirt"
                | "podzol"
                | "rooted_dirt"
                | "pale_moss_block"
                | "mycelium"
                | "muddy_mangrove_roots"
                | "mud"
                | "moss_block"
                | "farmland"
        );
    }
    match name {
        "cocoa" => {
            let Some(id) = loaded_state(world, *pos).await else {
                return false;
            };
            if !Block::from_state_id(id).is_some_and(|b| b.id == Block::COCOA.id) {
                // Placement validates the clicked face before the pod exists.
                return true;
            }
            let dir = crate::block::fixtures::dir(&prop(&Block::COCOA, id, "facing"));
            loaded_state(world, pos.offset(dir.to_offset()))
                .await
                .and_then(Block::from_state_id)
                .is_none_or(|b| cocoa_support(&b))
        }
        "nether_wart" => below.name == "soul_sand",
        "cactus" => {
            if !matches!(below.name, "sand" | "red_sand" | "cactus") {
                return false;
            }
            for dir in BlockDirection::horizontal() {
                if let Ok((nb, ns)) = world
                    .get_block_and_block_state(&pos.offset(dir.to_offset()))
                    .await
                    && (ns.is_solid || nb.name == "lava")
                    && !(pumpkin_config::advanced_config()
                        .auto_piston
                        .matches_crop("cactus")
                        && super::redstone::piston::auto_faces(world, &nb, ns.id, dir.opposite()))
                {
                    return false;
                }
            }
            true
        }
        "bamboo" | "bamboo_sapling" => matches!(
            below.name,
            "bamboo"
                | "bamboo_sapling"
                | "grass_block"
                | "dirt"
                | "coarse_dirt"
                | "podzol"
                | "sand"
                | "red_sand"
                | "gravel"
                | "mycelium"
                | "mud"
                | "moss_block"
        ),
        "kelp" | "kelp_plant" => {
            matches!(below.name, "kelp" | "kelp_plant") || below_state.is_solid
        }
        _ => true,
    }
}

mod growth;
use super::frosted_ice::light_at_least;
pub(crate) use growth::bone_meal;

// The center farmland contributes at full strength, the surrounding eight at
// quarter strength. Mixed rows avoid the same-species crowding penalty.
async fn farmland_tick(world: &World, block: &Block, pos: BlockPos) -> Option<u16> {
    let mut speed = 1.0_f32;
    let mut across_x = false;
    let mut across_z = false;
    let mut diagonal = false;
    let support = loaded_state(world, pos.down()).await?;
    if Block::from_state_id(support)?.id != Block::FARMLAND.id {
        return None;
    }
    for x in -1..=1 {
        for z in -1..=1 {
            let center = x == 0 && z == 0;
            let at = pos.offset(Vector3::new(x, 0, z));
            let ground = if center {
                Some(support)
            } else {
                loaded_state(world, at.down()).await
            };
            if let Some(id) = ground
                && Block::from_state_id(id).is_some_and(|b| b.id == Block::FARMLAND.id)
            {
                let wet = prop(&Block::FARMLAND, id, "moisture") != "0";
                let weight = if wet { 3.0 } else { 1.0 };
                speed += if center { weight } else { weight / 4.0 };
            }
            if !center
                && loaded_state(world, at)
                    .await
                    .and_then(Block::from_state_id)
                    .is_some_and(|b| b.id == block.id)
            {
                across_x |= z == 0;
                across_z |= x == 0;
                diagonal |= x != 0 && z != 0;
            }
        }
    }
    if diagonal || (across_x && across_z) {
        speed *= 0.5;
    }
    let pass = rand::thread_rng().gen_range(0..=(25.0 / speed) as u32) == 0;
    if !pass || !light_at_least(world, pos, 9).await {
        return None;
    }
    Some(support)
}

#[async_trait]
impl PumpkinBlock for CropBlock {
    async fn can_place_at(&self, world: &World, pos: &BlockPos) -> bool {
        can_crop_survive(world, self.0, pos).await
    }

    async fn on_scheduled_tick(&self, world: &Arc<World>, _block: &Block, pos: &BlockPos) {
        if let Ok((current, state)) = world.get_block_and_block_state(pos).await
            && current.name == self.0
            && !can_crop_survive(world, self.0, pos).await
        {
            world
                .break_if_unchanged(pos, None, BlockFlags::NOTIFY_ALL, Some(state.id))
                .await;
        }
    }

    async fn get_state_for_neighbor_update(
        &self,
        world: &World,
        block: &Block,
        state_id: u16,
        pos: &BlockPos,
        direction: &BlockDirection,
        _neighbor_pos: &BlockPos,
        neighbor_state: u16,
    ) -> u16 {
        if !can_crop_survive(world, self.0, pos).await {
            world
                .schedule_block_tick(block, *pos, 1, TickPriority::Normal)
                .await;
        }
        let neighbor = Block::from_state_id(neighbor_state);
        if self.0 == "kelp_plant"
            && *direction == BlockDirection::Up
            && neighbor
                .as_ref()
                .is_some_and(|b| !matches!(b.name, "kelp" | "kelp_plant"))
        {
            return state(&Block::KELP, Block::KELP.default_state_id, &[("age", "0")]);
        }
        let (fruit, stem) = match self.0 {
            "attached_melon_stem" => (Block::MELON, Block::MELON_STEM),
            "attached_pumpkin_stem" => (Block::PUMPKIN, Block::PUMPKIN_STEM),
            _ => return state_id,
        };
        if crate::block::fixtures::dir(&prop(block, state_id, "facing")) == *direction
            && neighbor.is_some_and(|b| b.id != fruit.id)
        {
            return state(&stem, stem.default_state_id, &[("age", "7")]);
        }
        state_id
    }

    fn has_random_tick(&self) -> bool {
        true
    }

    async fn random_tick(&self, block: &Block, world: &Arc<World>, pos: &BlockPos) {
        let Ok((current, cur)) = world.get_block_and_block_state(pos).await else {
            return;
        };
        if current.id != block.id {
            return;
        }
        let state_id = cur.id;

        match self.0 {
            "pitcher_crop" => {
                if prop(block, state_id, "half") == "lower"
                    && farmland_tick(world, block, *pos).await.is_some()
                    && let Some(plan) = growth::pitcher(world, *pos, state_id).await
                {
                    plan.commit(world).await;
                }
            }
            "wheat" | "carrots" | "potatoes" | "beetroots" | "melon_stem" | "pumpkin_stem"
            | "torchflower_crop" => {
                let beet = self.0 == "beetroots";
                let torch = self.0 == "torchflower_crop";
                let stem = matches!(self.0, "melon_stem" | "pumpkin_stem");
                let max = if beet { 3 } else { 7 };
                let age = prop(block, state_id, "age").parse::<u8>().unwrap_or(0);
                if (!stem && age >= max) || ((beet || torch) && rand::thread_rng().gen_ratio(1, 3))
                {
                    return;
                }
                let Some(support) = farmland_tick(world, block, *pos).await else {
                    return;
                };
                if age < max {
                    let next = if torch && age == 1 {
                        Block::TORCHFLOWER.default_state_id
                    } else {
                        state(block, state_id, &[("age", &(age + 1).to_string())])
                    };
                    world
                        .commit_block_group(
                            &HashMap::from([(*pos, state_id), (pos.down(), support)]),
                            &[(*pos, next)],
                            if torch {
                                BlockFlags::NOTIFY_ALL
                            } else {
                                BlockFlags::NOTIFY_LISTENERS
                            },
                        )
                        .await;
                    return;
                }
                // Mature stem spawns fruit on a random adjacent air block above soil.
                let dirs = BlockDirection::horizontal();
                let dir = dirs[usize::from(rand::random::<u8>()) % dirs.len()];
                let target = pos.offset(dir.to_offset());
                let Some(target_state) = loaded_state(world, target)
                    .await
                    .and_then(pumpkin_world::block::registry::get_state_by_state_id)
                else {
                    return;
                };
                if !target_state.air {
                    return;
                }
                let Some((soil, ground)) = loaded_state(world, target.down())
                    .await
                    .and_then(pumpkin_world::block::registry::get_block_and_state_by_state_id)
                else {
                    return;
                };
                if !matches!(
                    soil.name,
                    "farmland"
                        | "dirt"
                        | "grass_block"
                        | "coarse_dirt"
                        | "podzol"
                        | "rooted_dirt"
                        | "mud"
                        | "moss_block"
                ) {
                    return;
                }
                let (fruit, attached) = if self.0 == "melon_stem" {
                    (Block::MELON, Block::ATTACHED_MELON_STEM)
                } else {
                    (Block::PUMPKIN, Block::ATTACHED_PUMPKIN_STEM)
                };
                let facing_str = format!("{dir:?}").to_lowercase();
                let attached_state = state(
                    &attached,
                    attached.default_state_id,
                    &[("facing", &facing_str)],
                );
                world
                    .commit_block_group(
                        &HashMap::from([
                            (*pos, state_id),
                            (pos.down(), support),
                            (target, target_state.id),
                            (target.down(), ground.id),
                        ]),
                        &[(target, fruit.default_state_id), (*pos, attached_state)],
                        BlockFlags::NOTIFY_ALL,
                    )
                    .await;
            }
            "cactus" => {
                let Ok(above) = world.get_block_state(&pos.up()).await else {
                    return;
                };
                if !above.air {
                    return;
                }
                let mut height = 1;
                while world
                    .get_block(&BlockPos::new(pos.0.x, pos.0.y - height, pos.0.z))
                    .await
                    .is_ok_and(|b| b.id == Block::CACTUS.id)
                {
                    height += 1;
                    if height >= 3 {
                        return;
                    }
                }
                let age = prop(block, state_id, "age").parse::<u8>().unwrap_or(0);
                if age >= 15 {
                    let reset = state(block, state_id, &[("age", "0")]);
                    world
                        .commit_block_group(
                            &HashMap::from([(*pos, state_id), (pos.up(), above.id)]),
                            &[(*pos, reset), (pos.up(), Block::CACTUS.default_state_id)],
                            BlockFlags::NOTIFY_ALL,
                        )
                        .await;
                } else {
                    let next = state(block, state_id, &[("age", &(age + 1).to_string())]);
                    world
                        .replace_block_state(pos, state_id, next, BlockFlags::NOTIFY_LISTENERS)
                        .await;
                }
            }
            "bamboo_sapling" => {
                if let Ok(above) = world.get_block_state(&pos.up()).await
                    && above.air
                    && rand::random::<u8>() % 3 == 0
                    && light_at_least(world, pos.up(), 9).await
                {
                    let top = state(
                        &Block::BAMBOO,
                        Block::BAMBOO.default_state_id,
                        &[("leaves", "small")],
                    );
                    world
                        .commit_block_group(
                            &HashMap::from([(*pos, state_id), (pos.up(), above.id)]),
                            &[(*pos, Block::BAMBOO.default_state_id), (pos.up(), top)],
                            BlockFlags::NOTIFY_ALL,
                        )
                        .await;
                }
            }
            "bamboo" => {
                let Ok(above) = world.get_block_state(&pos.up()).await else {
                    return;
                };
                if !above.air
                    || prop(block, state_id, "stage") == "1"
                    || rand::random::<u8>() % 3 != 0
                    || !light_at_least(world, pos.up(), 9).await
                {
                    return;
                }
                let mut height = 1;
                while world
                    .get_block(&BlockPos::new(pos.0.x, pos.0.y - height, pos.0.z))
                    .await
                    .is_ok_and(|b| b.id == Block::BAMBOO.id)
                {
                    height += 1;
                    if height >= 16 {
                        return;
                    }
                }
                let top = growth::bamboo_state(height + 1);
                world
                    .commit_block_group(
                        &HashMap::from([(*pos, state_id), (pos.up(), above.id)]),
                        &[(pos.up(), top)],
                        BlockFlags::NOTIFY_ALL,
                    )
                    .await;
            }
            "kelp" => {
                let age = prop(block, state_id, "age").parse::<u8>().unwrap_or(0);
                if age >= 25 || !rand::thread_rng().gen_bool(0.14) {
                    return;
                }
                if let Ok((water, above)) = world.get_block_and_block_state(&pos.up()).await
                    && water.id == Block::WATER.id
                {
                    let top = state(
                        &Block::KELP,
                        Block::KELP.default_state_id,
                        &[("age", &(age + 1).to_string())],
                    );
                    world
                        .commit_block_group(
                            &HashMap::from([(*pos, state_id), (pos.up(), above.id)]),
                            &[(*pos, Block::KELP_PLANT.default_state_id), (pos.up(), top)],
                            BlockFlags::NOTIFY_ALL,
                        )
                        .await;
                }
            }
            "nether_wart" => {
                let age = prop(block, state_id, "age").parse::<u8>().unwrap_or(0);
                if age < 3
                    && rand::thread_rng().gen_ratio(1, 10)
                    && let Some(soil) = loaded_state(world, pos.down()).await
                    && Block::from_state_id(soil).is_some_and(|b| b.id == Block::SOUL_SAND.id)
                {
                    let next = state(block, state_id, &[("age", &(age + 1).to_string())]);
                    world
                        .commit_block_group(
                            &HashMap::from([(*pos, state_id), (pos.down(), soil)]),
                            &[(*pos, next)],
                            BlockFlags::NOTIFY_ALL,
                        )
                        .await;
                }
            }
            "sweet_berry_bush" => {
                let age = prop(block, state_id, "age").parse::<u8>().unwrap_or(0);
                if age < 3
                    && rand::random::<u8>() % 5 == 0
                    && light_at_least(world, pos.up(), 9).await
                {
                    let next = state(block, state_id, &[("age", &(age + 1).to_string())]);
                    world
                        .replace_block_state(pos, state_id, next, BlockFlags::NOTIFY_LISTENERS)
                        .await;
                }
            }
            "cocoa" => {
                let age = prop(block, state_id, "age").parse::<u8>().unwrap_or(0);
                if age < 2 && rand::random::<u8>() % 5 == 0 {
                    let next = state(block, state_id, &[("age", &(age + 1).to_string())]);
                    world
                        .replace_block_state(pos, state_id, next, BlockFlags::NOTIFY_LISTENERS)
                        .await;
                }
            }
            "mangrove_propagule" if prop(block, state_id, "hanging") == "true" => {
                let age = prop(block, state_id, "age").parse::<u8>().unwrap_or(4);
                if age < 4
                    && let Some(support) = loaded_state(world, pos.up()).await
                    && Block::from_state_id(support).is_some_and(|b| b.name == "mangrove_leaves")
                {
                    let next = state(block, state_id, &[("age", &(age + 1).to_string())]);
                    world
                        .commit_block_group(
                            &HashMap::from([(*pos, state_id), (pos.up(), support)]),
                            &[(*pos, next)],
                            BlockFlags::NOTIFY_LISTENERS,
                        )
                        .await;
                }
            }
            name if SAPLINGS.contains(&name) => {
                if rand::random::<u8>() % 7 != 0
                    || !light_at_least(world, pos.up(), 9).await
                    || !can_crop_survive(world, name, pos).await
                {
                    return;
                }
                let stage = prop(block, state_id, "stage").parse::<u8>().unwrap_or(0);
                if stage == 0 {
                    let next = state(block, state_id, &[("stage", "1")]);
                    world
                        .replace_block_state(pos, state_id, next, BlockFlags::NOTIFY_LISTENERS)
                        .await;
                } else {
                    if let Some(plan) = growth::tree(world, block, *pos, state_id).await {
                        plan.commit(world).await;
                    }
                }
            }
            _ => {}
        }
    }
}
