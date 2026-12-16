use blocks::crops::register_crop_blocks;
use blocks::dirt_path::DirtPathBlock;
use blocks::doors::register_door_blocks;
use blocks::falling::register_falling_blocks;
use blocks::farmland::FarmLandBlock;
use blocks::fence_gates::register_fence_gate_blocks;
use blocks::fences::register_fence_blocks;
use blocks::fire::FireBlock;
use blocks::fluids::register_fluid_blocks;
use blocks::logs::register_log_blocks;
use blocks::redstone::buttons::register_button_blocks;
use blocks::redstone::comparator::ComparatorBlock;
use blocks::redstone::copper_bulb::register_copper_bulbs;
use blocks::redstone::daylight_detector::DaylightDetectorBlock;
use blocks::redstone::dispenser::{CrafterBlock, DispenserBlock, DropperBlock};
use blocks::redstone::note_block::NoteBlock;
use blocks::redstone::observer::ObserverBlock;
use blocks::redstone::piston::PistonBlock;
use blocks::redstone::redstone_block::RedstoneBlock;
use blocks::redstone::redstone_lamp::RedstoneLamp;
use blocks::redstone::redstone_torch::register_redstone_torch_blocks;
use blocks::redstone::redstone_wire::RedstoneWireBlock;
use blocks::redstone::repeater::RepeaterBlock;
use blocks::redstone::sculk_sensor::register_sculk_sensors;
use blocks::redstone::target_block::TargetBlock;
use blocks::redstone::tripwire::{TripwireBlock, TripwireHookBlock};
use blocks::sugar_cane::SugarCaneBlock;
use blocks::torches::register_torch_blocks;
use blocks::{
    chest::ChestBlock, furnace::FurnaceBlock, redstone::lever::LeverBlock, tnt::TNTBlock,
};
use pumpkin_data::block::{Block, BlockState};
use pumpkin_data::entity::EntityType;
use pumpkin_data::item::Item;
use pumpkin_util::loot_table::{
    AlternativeEntry, ItemEntry, LootCondition, LootPool, LootPoolEntryTypes, LootTable,
};
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::item::ItemStack;
use rand::Rng;

use crate::block::registry::BlockRegistry;
use crate::entity::item::ItemEntity;
use crate::world::World;
use crate::{block::blocks::crafting_table::CraftingTableBlock, entity::player::Player};
use crate::{block::blocks::jukebox::JukeboxBlock, entity::experience_orb::ExperienceOrbEntity};
use std::sync::Arc;

pub(crate) mod blocks;
pub(crate) mod fixtures;
pub mod pumpkin_block;
pub mod registry;
pub mod spawner;
pub(crate) mod storage;

#[must_use]
pub fn default_registry() -> Arc<BlockRegistry> {
    let mut manager = BlockRegistry::default();

    manager.register(JukeboxBlock);
    manager.register(SugarCaneBlock);
    manager.register(CraftingTableBlock);
    manager.register(FurnaceBlock("furnace"));
    manager.register(FurnaceBlock("smoker"));
    manager.register(FurnaceBlock("blast_furnace"));
    for name in [
        "brewing_stand",
        "enchanting_table",
        "smithing_table",
        "cartography_table",
        "beacon",
        "anvil",
        "chipped_anvil",
        "damaged_anvil",
    ] {
        manager.register(blocks::chest::StorageBlock(name));
    }
    manager.register(ChestBlock);
    manager.register(blocks::chest::StorageBlock("barrel"));
    manager.register(blocks::chest::StorageBlock("ender_chest"));
    for id in pumpkin_data::tag::get_tag_values(
        pumpkin_data::tag::RegistryKey::Block,
        "minecraft:trapdoors",
    )
    .unwrap()
    {
        if !id.ends_with("iron_trapdoor") {
            manager.register(blocks::doors::Trapdoor(id));
        }
    }
    manager.register(TNTBlock);
    manager.register(FireBlock);
    manager.register(LeverBlock);
    manager.register(DirtPathBlock);
    manager.register(FarmLandBlock);
    manager.register(RedstoneWireBlock);
    manager.register(RedstoneBlock);
    manager.register(RedstoneLamp);
    manager.register(RepeaterBlock);
    manager.register(ComparatorBlock);
    manager.register(DaylightDetectorBlock);
    manager.register(NoteBlock);
    manager.register(TripwireHookBlock);
    manager.register(TripwireBlock);
    manager.register(DispenserBlock);
    manager.register(DropperBlock);
    manager.register(CrafterBlock);
    manager.register(ObserverBlock);
    register_copper_bulbs(&mut manager);
    register_sculk_sensors(&mut manager);
    manager.register(PistonBlock("piston"));
    manager.register(PistonBlock("sticky_piston"));
    blocks::redstone::plates::register(&mut manager);
    manager.register(TargetBlock);

    register_door_blocks(&mut manager);
    register_fence_blocks(&mut manager);
    register_fence_gate_blocks(&mut manager);
    register_log_blocks(&mut manager);
    register_button_blocks(&mut manager);
    register_torch_blocks(&mut manager);
    register_redstone_torch_blocks(&mut manager);
    register_falling_blocks(&mut manager);
    register_fluid_blocks(&mut manager);
    register_crop_blocks(&mut manager);

    Arc::new(manager)
}

pub async fn drop_loot(
    world: &Arc<World>,
    block: &Block,
    pos: &BlockPos,
    experience: bool,
    state_id: u16,
) {
    if block.name.ends_with("shulker_box") {
        return;
    }
    if let Some(table) = &block.loot_table {
        let props =
            Block::properties(block, state_id).map_or_else(Vec::new, |props| props.to_props());
        let loot = table.get_loot(
            &props
                .iter()
                .map(|(key, value)| (key.as_str(), value.as_str()))
                .collect::<Vec<_>>(),
        );
        for stack in loot {
            drop_stack(world, pos, stack).await;
        }
    }

    if experience {
        if let Some(experience) = &block.experience {
            let amount = experience.experience.get();
            // TODO: Silk touch gives no exp
            if amount > 0 {
                ExperienceOrbEntity::spawn(world, pos.to_f64(), amount as u32).await;
            }
        }
    }
}

#[allow(dead_code)]
pub(crate) async fn drop_stack(world: &Arc<World>, pos: &BlockPos, stack: ItemStack) {
    let height = EntityType::ITEM.dimension[1] / 2.0;
    let pos = Vector3::new(
        f64::from(pos.0.x) + 0.5 + rand::thread_rng().gen_range(-0.25..0.25),
        f64::from(pos.0.y) + 0.5 + rand::thread_rng().gen_range(-0.25..0.25) - f64::from(height),
        f64::from(pos.0.z) + 0.5 + rand::thread_rng().gen_range(-0.25..0.25),
    );

    let entity = world.create_entity(pos, EntityType::ITEM);
    let item_entity = Arc::new(ItemEntity::from_stack(entity, stack).await);
    world.spawn_entity(item_entity.clone()).await;
    item_entity.send_meta_packet().await;
}

pub async fn calc_block_breaking(player: &Player, state: &BlockState, block_name: &str) -> f32 {
    let hardness = state.hardness;
    #[expect(clippy::float_cmp)]
    if hardness == -1.0 {
        // unbreakable
        return 0.0;
    }
    let i = if player.can_harvest(state, block_name).await {
        30
    } else {
        100
    };

    player.get_mining_speed(block_name).await / hardness / i as f32
}

// These traits need to be implemented here so they have access to pumpkin_data

trait LootTableExt {
    fn get_loot(&self, block_props: &[(&str, &str)]) -> Vec<ItemStack>;
}

impl LootTableExt for LootTable {
    fn get_loot(&self, block_props: &[(&str, &str)]) -> Vec<ItemStack> {
        let mut items = vec![];
        if let Some(pools) = &self.pools {
            for i in 0..pools.len() {
                let pool = &pools[i];
                items.extend_from_slice(&pool.get_loot(block_props));
            }
        }
        items
    }
}

trait LootPoolExt {
    fn get_loot(&self, block_props: &[(&str, &str)]) -> Vec<ItemStack>;
}

impl LootPoolExt for LootPool {
    fn get_loot(&self, block_props: &[(&str, &str)]) -> Vec<ItemStack> {
        let i = self.rolls.round() as i32 + self.bonus_rolls.floor() as i32; // TODO: mul by luck
        let mut items = vec![];
        for _ in 0..i {
            for entry_idx in 0..self.entries.len() {
                let entry = &self.entries[entry_idx];
                if let Some(conditions) = &entry.conditions {
                    if !conditions.iter().all(|c| c.test(block_props)) {
                        continue;
                    }
                }
                items.extend_from_slice(&entry.content.get_items(block_props));
            }
        }
        items
    }
}

trait ItemEntryExt {
    fn get_items(&self) -> Vec<ItemStack>;
}

impl ItemEntryExt for ItemEntry {
    fn get_items(&self) -> Vec<ItemStack> {
        let item = self.name.strip_prefix("minecraft:").unwrap_or(self.name);
        Item::from_registry_key(item).map_or_else(Vec::new, |item| vec![ItemStack::new(1, item)])
    }
}

trait AlternativeEntryExt {
    fn get_items(&self, block_props: &[(&str, &str)]) -> Vec<ItemStack>;
}

impl AlternativeEntryExt for AlternativeEntry {
    fn get_items(&self, block_props: &[(&str, &str)]) -> Vec<ItemStack> {
        let mut items = vec![];
        for i in 0..self.children.len() {
            let child = &self.children[i];
            if let Some(conditions) = &child.conditions {
                if !conditions.iter().all(|c| c.test(block_props)) {
                    continue;
                }
            }
            items.extend_from_slice(&child.content.get_items(block_props));
        }
        items
    }
}

trait LootPoolEntryTypesExt {
    fn get_items(&self, block_props: &[(&str, &str)]) -> Vec<ItemStack>;
}

impl LootPoolEntryTypesExt for LootPoolEntryTypes {
    fn get_items(&self, block_props: &[(&str, &str)]) -> Vec<ItemStack> {
        match self {
            Self::Item(item_entry) => item_entry.get_items(),
            Self::Alternatives(alternative) => alternative.get_items(block_props),
            Self::Empty
            | Self::LootTable
            | Self::Dynamic
            | Self::Tag
            | Self::Sequence
            | Self::Group => Vec::new(),
        }
    }
}

trait LootConditionExt {
    fn test(&self, block_props: &[(&str, &str)]) -> bool;
}

impl LootConditionExt for LootCondition {
    // TODO: This is trash. Make this right
    fn test(&self, block_props: &[(&str, &str)]) -> bool {
        match self {
            Self::SurvivesExplosion => true,
            Self::BlockStateProperty { properties } => properties
                .iter()
                .all(|(key, value)| block_props.iter().any(|(k, v)| k == key && v == value)),
            _ => false,
        }
    }
}
