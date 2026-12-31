use super::{FARMLAND_CROPS, SAPLINGS, can_crop_survive};
use crate::{
    block::{
        fixtures::{prop, state},
        try_drop_stack,
    },
    entity::ai::path::loaded_state,
    world::{BlockFlags, World},
};
use pumpkin_data::{block::Block, item::Item};
use pumpkin_util::math::{position::BlockPos, vector3::Vector3};
use pumpkin_world::{block::registry::get_state_by_state_id, item::ItemStack};
use rand::Rng;
use std::{collections::HashMap, sync::Arc};

pub(crate) struct Growth {
    origin: BlockPos,
    observed: HashMap<BlockPos, u16>,
    writes: Vec<(BlockPos, u16)>,
    flower: Option<Item>,
}

impl Growth {
    fn new(at: BlockPos, id: u16) -> Self {
        Self {
            origin: at,
            observed: HashMap::from([(at, id)]),
            writes: vec![],
            flower: None,
        }
    }

    // Repeated visits must retain the first observation until the grouped write.
    async fn read(&mut self, world: &World, pos: BlockPos) -> Option<u16> {
        if !(-64..320).contains(&pos.0.y) {
            return None;
        }
        if let Some(id) = self.observed.get(&pos) {
            return Some(*id);
        }
        let id = loaded_state(world, pos).await?;
        self.observed.insert(pos, id);
        Some(id)
    }

    async fn air(&mut self, world: &World, at: BlockPos) -> bool {
        self.read(world, at)
            .await
            .and_then(get_state_by_state_id)
            .is_some_and(|s| s.air)
    }

    fn double(&mut self, at: BlockPos, plant: Block) {
        for (pos, half) in [(at, "lower"), (at.up(), "upper")] {
            self.writes.push((
                pos,
                state(&plant, plant.default_state_id, &[("half", half)]),
            ));
        }
    }

    pub(super) async fn commit(&self, world: &Arc<World>) -> bool {
        {
            let border = world.worldborder.lock().await;
            if !border.contains_block(&self.origin)
                || self.writes.iter().any(|(at, _)| !border.contains_block(at))
            {
                return false;
            }
        }
        world
            .commit_block_group(&self.observed, &self.writes, BlockFlags::NOTIFY_ALL)
            .await
    }

    pub(crate) async fn apply(self, world: &Arc<World>, pos: BlockPos) -> bool {
        if self.origin != pos || !self.commit(world).await {
            return false;
        }
        if let Some(item) = self.flower
            && !try_drop_stack(world, &pos, ItemStack::new(1, item)).await
        {
            return false;
        }
        world
            .broadcast_packet_all(&pumpkin_protocol::client::play::CWorldEvent::new(
                1505, pos, 0, false,
            ))
            .await;
        true
    }
}

pub(super) async fn pitcher(w: &World, at: BlockPos, id: u16) -> Option<Growth> {
    let b = &Block::PITCHER_CROP;
    let mut plan = Growth::new(at, id);
    let p = if prop(b, id, "half") == "upper" {
        at.down()
    } else {
        at
    };
    let lo = plan.read(w, p).await?;
    if Block::from_state_id(lo)?.id != b.id
        || prop(b, lo, "half") != "lower"
        || Block::from_state_id(plan.read(w, p.down()).await?)?.id != Block::FARMLAND.id
    {
        return None;
    }
    let age = prop(b, lo, "age").parse::<u8>().ok()?;
    if age >= 4 {
        return None;
    }
    let next = (age + 1).to_string();
    if age >= 2 {
        let top = plan.read(w, p.up()).await?;
        if age == 2 {
            if !get_state_by_state_id(top)?.air {
                return None;
            }
        } else if Block::from_state_id(top)?.id != b.id
            || prop(b, top, "half") != "upper"
            || prop(b, top, "age") != prop(b, lo, "age")
        {
            return None;
        }
        plan.writes
            .push((p.up(), state(b, lo, &[("age", &next), ("half", "upper")])));
    }
    plan.writes.push((p, state(b, lo, &[("age", &next)])));
    Some(plan)
}

pub(crate) async fn bone_meal(
    world: &World,
    p: BlockPos,
    expected: Option<&Block>,
) -> Option<Growth> {
    let id = loaded_state(world, p).await?;
    let b = Block::from_state_id(id)?;
    if expected.is_some_and(|old| old.id != b.id) {
        return None;
    }
    let mut plan = Growth::new(p, id);
    let name = b.name;
    if name == "pitcher_crop" {
        return pitcher(world, p, id).await;
    }
    if FARMLAND_CROPS.contains(&name)
        || (SAPLINGS.contains(&name)
            && !(name == "mangrove_propagule" && prop(&b, id, "hanging") == "true"))
        || matches!(
            name,
            "sweet_berry_bush" | "bamboo" | "bamboo_sapling" | "kelp" | "kelp_plant"
        )
    {
        plan.read(world, p.down()).await?;
        if !can_crop_survive(world, name, &p).await {
            return None;
        }
    }
    if name == "cocoa" {
        let dir = crate::block::fixtures::dir(&prop(&b, id, "facing"));
        let support = plan.read(world, p.offset(dir.to_offset())).await?;
        if !super::cocoa_support(&Block::from_state_id(support)?) {
            return None;
        }
    }
    match name {
        "torchflower_crop" => {
            let next = if prop(&b, id, "age") == "0" {
                state(&b, id, &[("age", "1")])
            } else {
                Block::TORCHFLOWER.default_state_id
            };
            plan.writes.push((p, next));
        }
        "wheat" | "potatoes" | "carrots" | "pumpkin_stem" | "melon_stem" | "beetroots"
        | "sweet_berry_bush" | "cocoa" => {
            let age = prop(&b, id, "age").parse::<u8>().ok()?;
            let max = match name {
                "beetroots" | "sweet_berry_bush" => 3,
                "cocoa" => 2,
                _ => 7,
            };
            if age >= max {
                return None;
            }
            let step = match name {
                "beetroots" => rand::thread_rng().gen_range(2..=5) / 3,
                "sweet_berry_bush" | "cocoa" => 1,
                _ => rand::thread_rng().gen_range(2..=5),
            };
            let next = state(&b, id, &[("age", &(age + step).min(max).to_string())]);
            plan.writes.push((p, next));
        }
        "grass_block" | "moss_block" | "pale_moss_block" | "crimson_nylium" | "warped_nylium" => {
            ground::scatter(&mut plan, world, p, &b).await?;
        }
        "azalea" | "flowering_azalea" => {
            use pumpkin_data::tag::Tagable;
            let soil = Block::from_state_id(plan.read(world, p.down()).await?)?;
            if soil.is_tagged_with("minecraft:azalea_grows_on") != Some(true) {
                return None;
            }
            if rand::thread_rng().gen_bool(0.45) {
                return tree(world, &b, p, id).await;
            }
        }
        "mangrove_propagule" if prop(&b, id, "hanging") == "true" => {
            if Block::from_state_id(plan.read(world, p.up()).await?)?.name != "mangrove_leaves" {
                return None;
            }
            let age = prop(&b, id, "age").parse::<u8>().ok()?;
            if age >= 4 {
                return None;
            }
            plan.writes
                .push((p, state(&b, id, &[("age", &(age + 1).to_string())])));
        }
        "short_grass" | "fern" => {
            if !get_state_by_state_id(plan.read(world, p.up()).await?)?.air {
                return None;
            }
            let plant = if name == "fern" {
                Block::LARGE_FERN
            } else {
                Block::TALL_GRASS
            };
            plan.double(p, plant);
        }
        "sunflower" | "rose_bush" | "lilac" | "peony" => {
            let other = if prop(&b, id, "half") == "upper" {
                p.down()
            } else {
                p.up()
            };
            let other_id = plan.read(world, other).await?;
            if Block::from_state_id(other_id)?.id != b.id
                || prop(&b, other_id, "half") == prop(&b, id, "half")
            {
                return None;
            }
            plan.flower = Some(Item::from_registry_key(name)?);
        }
        n if SAPLINGS.contains(&n) => {
            // A valid application can use meal without advancing the sapling.
            if rand::thread_rng().gen_bool(0.45) {
                if prop(&b, id, "stage") == "0" {
                    plan.writes.push((p, state(&b, id, &[("stage", "1")])));
                } else {
                    return tree(world, &b, p, id).await;
                }
            }
        }
        "bamboo" | "bamboo_sapling" => {
            let mut top = p;
            let mut bottom = p;
            let mut height = 1;
            while Block::from_state_id(plan.read(world, top.up()).await?)?.id == Block::BAMBOO.id {
                top = top.up();
                height += 1;
                if height >= 16 {
                    return None;
                }
            }
            while Block::from_state_id(plan.read(world, bottom.down()).await?)?.id
                == Block::BAMBOO.id
            {
                bottom = bottom.down();
                height += 1;
                if height >= 16 {
                    return None;
                }
            }
            if name == "bamboo" && prop(&Block::BAMBOO, plan.observed[&top], "stage") == "1" {
                return None;
            }
            if name == "bamboo_sapling" {
                plan.writes.push((p, Block::BAMBOO.default_state_id));
            }
            let count = rand::thread_rng().gen_range(1..=2).min(16 - height);
            for i in 1..=count {
                top = top.up();
                if !get_state_by_state_id(plan.read(world, top).await?)?.air {
                    if i == 1 {
                        return None;
                    }
                    break;
                }
                let next = bamboo_state(height + i);
                plan.writes.push((top, next));
                if prop(&Block::BAMBOO, next, "stage") == "1" {
                    break;
                }
            }
        }
        "kelp" | "kelp_plant" => {
            let mut top = p;
            while Block::from_state_id(plan.read(world, top).await?)?.id == Block::KELP_PLANT.id {
                top = top.up();
            }
            let head = plan.observed[&top];
            if Block::from_state_id(head)?.id != Block::KELP.id {
                return None;
            }
            let age = prop(&Block::KELP, head, "age").parse::<u8>().ok()?;
            let mut count = 0;
            let limit = rand::thread_rng().gen_range(1..=3);
            for i in 1..=limit {
                let Some(water) = plan.read(world, top.up()).await else {
                    break;
                };
                if Block::from_state_id(water)?.id != Block::WATER.id {
                    break;
                }
                plan.writes.push((top, Block::KELP_PLANT.default_state_id));
                top = top.up();
                count = i;
            }
            if count == 0 {
                return None;
            }
            plan.writes.push((
                top,
                state(
                    &Block::KELP,
                    head,
                    &[("age", &(age + count).min(25).to_string())],
                ),
            ));
        }
        _ => extra::fertilize(&mut plan, world, p, &b, id).await?,
    }
    Some(plan)
}

pub(super) fn bamboo_state(height: i32) -> u16 {
    let leaves = if height > 3 { "large" } else { "small" };
    let age = if height > 3 { "1" } else { "0" };
    let stage = if height >= 16 || (height >= 12 && rand::thread_rng().gen_bool(0.25)) {
        "1"
    } else {
        "0"
    };
    state(
        &Block::BAMBOO,
        Block::BAMBOO.default_state_id,
        &[("leaves", leaves), ("age", age), ("stage", stage)],
    )
}

mod extra;
mod ground;
mod trees;
pub(super) use trees::tree;
