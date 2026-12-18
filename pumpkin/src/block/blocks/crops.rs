use std::sync::Arc;

use async_trait::async_trait;
use pumpkin_data::block::Block;
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::{block::BlockDirection, chunk::TickPriority};

use crate::{
    block::{
        fixtures::{prop, state},
        pumpkin_block::{BlockMetadata, PumpkinBlock},
        registry::BlockRegistry,
    },
    world::{BlockFlags, World},
};

const FARMLAND_CROPS: &[&str] = &[
    "wheat",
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
];

const OTHER_GROWABLES: &[&str] = &[
    "cactus",
    "bamboo",
    "bamboo_sapling",
    "kelp",
    "kelp_plant",
    "sweet_berry_bush",
    "cocoa",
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

async fn can_crop_survive(world: &World, name: &str, pos: &BlockPos) -> bool {
    let Ok((below, below_state)) = world.get_block_and_block_state(&pos.down()).await else {
        return false;
    };
    if FARMLAND_CROPS.contains(&name) {
        return below.name == "farmland";
    }
    if SAPLINGS.contains(&name) || name == "sweet_berry_bush" {
        return matches!(
            below.name,
            "grass_block"
                | "dirt"
                | "coarse_dirt"
                | "podzol"
                | "rooted_dirt"
                | "mud"
                | "moss_block"
                | "farmland"
        );
    }
    match name {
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

async fn grow_sapling_tree(world: &Arc<World>, sapling_name: &str, pos: &BlockPos) {
    let Some(wood) = sapling_name.strip_suffix("_sapling") else {
        return;
    };
    let Some(log) = Block::from_registry_key(&format!("{wood}_log")) else {
        return;
    };
    let leaves = Block::from_registry_key(&format!("{wood}_leaves")).unwrap_or(Block::OAK_LEAVES);

    // Ensure trunk headroom is clear before growing.
    let height = 4 + i32::from(rand::random::<u8>() % 3);
    for dy in 1..=height {
        let check = BlockPos::new(pos.0.x, pos.0.y + dy, pos.0.z);
        if !world
            .get_block_state(&check)
            .await
            .is_ok_and(|s| s.air || s.replaceable)
        {
            return;
        }
    }

    for dy in 0..height {
        let trunk = BlockPos::new(pos.0.x, pos.0.y + dy, pos.0.z);
        world
            .set_block_state(&trunk, log.default_state_id, BlockFlags::NOTIFY_ALL)
            .await;
    }

    for dy in (height - 2)..=(height + 1) {
        let radius: i32 = if dy >= height { 1 } else { 2 };
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                if dx == 0 && dz == 0 && dy < height {
                    continue;
                }
                if dy == height + 1 && dx.abs() + dz.abs() > 1 {
                    continue;
                }
                let leaf_pos = BlockPos::new(pos.0.x + dx, pos.0.y + dy, pos.0.z + dz);
                if world
                    .get_block_state(&leaf_pos)
                    .await
                    .is_ok_and(|s| s.air || s.replaceable)
                {
                    world
                        .set_block_state(&leaf_pos, leaves.default_state_id, BlockFlags::NOTIFY_ALL)
                        .await;
                }
            }
        }
    }
}

#[async_trait]
impl PumpkinBlock for CropBlock {
    async fn on_scheduled_tick(&self, world: &Arc<World>, _block: &Block, pos: &BlockPos) {
        if !can_crop_survive(world, self.0, pos).await {
            world.break_block(pos, None, BlockFlags::NOTIFY_ALL).await;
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

    async fn random_tick(&self, block: &Block, world: &Arc<World>, pos: &BlockPos) {
        let Ok(cur) = world.get_block_state(pos).await else {
            return;
        };
        let state_id = cur.id;

        match self.0 {
            "wheat" | "carrots" | "potatoes" | "beetroots" => {
                let max_age: u8 = if self.0 == "beetroots" { 3 } else { 7 };
                let age = prop(block, state_id, "age").parse::<u8>().unwrap_or(0);
                if age >= max_age {
                    return;
                }
                // Hydrated farmland grows significantly faster than dry farmland.
                let hydrated = world
                    .get_block_and_block_state(&pos.down())
                    .await
                    .is_ok_and(|(b, s)| {
                        b.name == "farmland"
                            && prop(&b, s.id, "moisture").parse::<u8>().unwrap_or(0) > 0
                    });
                let chance_bound = if hydrated { 3u8 } else { 6u8 };
                if rand::random::<u8>() % chance_bound != 0 {
                    return;
                }
                let next = state(block, state_id, &[("age", &(age + 1).to_string())]);
                world
                    .set_block_state(pos, next, BlockFlags::NOTIFY_LISTENERS)
                    .await;
            }
            "melon_stem" | "pumpkin_stem" => {
                let age = prop(block, state_id, "age").parse::<u8>().unwrap_or(0);
                if age < 7 {
                    if rand::random::<u8>() % 3 == 0 {
                        let next = state(block, state_id, &[("age", &(age + 1).to_string())]);
                        world
                            .set_block_state(pos, next, BlockFlags::NOTIFY_LISTENERS)
                            .await;
                    }
                    return;
                }
                // Mature stem spawns fruit on a random adjacent air block above soil.
                let dirs = BlockDirection::horizontal();
                let dir = dirs[usize::from(rand::random::<u8>()) % dirs.len()];
                let target = pos.offset(dir.to_offset());
                if !world.get_block_state(&target).await.is_ok_and(|s| s.air) {
                    return;
                }
                let valid_base = world.get_block(&target.down()).await.is_ok_and(|b| {
                    matches!(
                        b.name,
                        "farmland"
                            | "dirt"
                            | "grass_block"
                            | "coarse_dirt"
                            | "podzol"
                            | "rooted_dirt"
                            | "mud"
                            | "moss_block"
                    )
                });
                if !valid_base {
                    return;
                }
                let (fruit, attached) = if self.0 == "melon_stem" {
                    (Block::MELON, Block::ATTACHED_MELON_STEM)
                } else {
                    (Block::PUMPKIN, Block::ATTACHED_PUMPKIN_STEM)
                };
                let Ok(target_state) = world.get_block_state(&target).await else {
                    return;
                };
                if !target_state.air
                    || !world
                        .replace_block_state(
                            &target,
                            target_state.id,
                            fruit.default_state_id,
                            BlockFlags::NOTIFY_ALL,
                        )
                        .await
                {
                    return;
                }
                let facing_str = format!("{dir:?}").to_lowercase();
                let attached_state = state(
                    &attached,
                    attached.default_state_id,
                    &[("facing", &facing_str)],
                );
                if world
                    .get_block(&target)
                    .await
                    .is_ok_and(|b| b.id == fruit.id)
                {
                    world
                        .replace_block_state(pos, state_id, attached_state, BlockFlags::NOTIFY_ALL)
                        .await;
                }
            }
            "cactus" => {
                if !world.get_block_state(&pos.up()).await.is_ok_and(|s| s.air) {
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
                    world
                        .set_block_state(
                            &pos.up(),
                            Block::CACTUS.default_state_id,
                            BlockFlags::NOTIFY_ALL,
                        )
                        .await;
                    let reset = state(block, state_id, &[("age", "0")]);
                    world
                        .set_block_state(pos, reset, BlockFlags::NOTIFY_LISTENERS)
                        .await;
                } else {
                    let next = state(block, state_id, &[("age", &(age + 1).to_string())]);
                    world
                        .set_block_state(pos, next, BlockFlags::NOTIFY_LISTENERS)
                        .await;
                }
            }
            "bamboo_sapling" => {
                if world.get_block_state(&pos.up()).await.is_ok_and(|s| s.air)
                    && rand::random::<u8>() % 3 == 0
                {
                    world
                        .set_block_state(
                            pos,
                            Block::BAMBOO.default_state_id,
                            BlockFlags::NOTIFY_ALL,
                        )
                        .await;
                    let top = state(
                        &Block::BAMBOO,
                        Block::BAMBOO.default_state_id,
                        &[("leaves", "small")],
                    );
                    world
                        .set_block_state(&pos.up(), top, BlockFlags::NOTIFY_ALL)
                        .await;
                }
            }
            "bamboo" => {
                if !world.get_block_state(&pos.up()).await.is_ok_and(|s| s.air)
                    || rand::random::<u8>() % 3 != 0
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
                    if height >= 14 {
                        return;
                    }
                }
                let leaves = if height >= 3 { "large" } else { "small" };
                let age = if height >= 3 { "1" } else { "0" };
                let top = state(
                    &Block::BAMBOO,
                    Block::BAMBOO.default_state_id,
                    &[("leaves", leaves), ("age", age)],
                );
                world
                    .set_block_state(&pos.up(), top, BlockFlags::NOTIFY_ALL)
                    .await;
            }
            "kelp" => {
                let age = prop(block, state_id, "age").parse::<u8>().unwrap_or(0);
                if age >= 25 || rand::random::<u8>() % 7 != 0 {
                    return;
                }
                if world
                    .get_block(&pos.up())
                    .await
                    .is_ok_and(|b| b.id == Block::WATER.id)
                {
                    world
                        .set_block_state(
                            pos,
                            Block::KELP_PLANT.default_state_id,
                            BlockFlags::NOTIFY_LISTENERS,
                        )
                        .await;
                    let top = state(
                        &Block::KELP,
                        Block::KELP.default_state_id,
                        &[("age", &(age + 1).to_string())],
                    );
                    world
                        .set_block_state(&pos.up(), top, BlockFlags::NOTIFY_ALL)
                        .await;
                }
            }
            "sweet_berry_bush" => {
                let age = prop(block, state_id, "age").parse::<u8>().unwrap_or(0);
                if age < 3 && rand::random::<u8>() % 5 == 0 {
                    let next = state(block, state_id, &[("age", &(age + 1).to_string())]);
                    world
                        .set_block_state(pos, next, BlockFlags::NOTIFY_LISTENERS)
                        .await;
                }
            }
            "cocoa" => {
                let age = prop(block, state_id, "age").parse::<u8>().unwrap_or(0);
                if age < 2 && rand::random::<u8>() % 5 == 0 {
                    let next = state(block, state_id, &[("age", &(age + 1).to_string())]);
                    world
                        .set_block_state(pos, next, BlockFlags::NOTIFY_LISTENERS)
                        .await;
                }
            }
            name if SAPLINGS.contains(&name) => {
                if rand::random::<u8>() % 7 != 0 {
                    return;
                }
                let stage = prop(block, state_id, "stage").parse::<u8>().unwrap_or(0);
                if stage == 0 {
                    let next = state(block, state_id, &[("stage", "1")]);
                    world
                        .set_block_state(pos, next, BlockFlags::NOTIFY_LISTENERS)
                        .await;
                } else {
                    grow_sapling_tree(world, name, pos).await;
                }
            }
            _ => {}
        }
    }
}
