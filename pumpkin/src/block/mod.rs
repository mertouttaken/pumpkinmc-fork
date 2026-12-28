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
    ItemEntry, LootAction, LootCondition, LootFunction, LootPoolEntry, LootPoolEntryTypes,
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
pub(crate) mod interactive;
pub mod pumpkin_block;
pub mod registry;
pub mod spawner;
pub(crate) mod storage;
pub(crate) mod structures;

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
        "grindstone",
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
    structures::register(&mut manager);
    manager.register(DirtPathBlock);
    manager.register(blocks::frosted_ice::FrostedIce);
    manager.register(blocks::frosted_ice::IceBlock);
    manager.register(blocks::frosted_ice::SnowLayerBlock);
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
    drop_with_context(
        world,
        block,
        pos,
        experience,
        state_id,
        DropContext::default(),
    )
    .await;
}

#[derive(Default)]
pub(crate) struct DropContext {
    pub tool: Option<ItemStack>,
    pub copied: Vec<(i32, Vec<u8>)>,
    pub projectile: bool,
    pub player: bool,
    pub explosion_radius: Option<f32>,
    // Captured by the block write before either half disappears.
    pub matching_half: Option<bool>,
}

pub(crate) async fn drop_with_context(
    world: &Arc<World>,
    block: &Block,
    pos: &BlockPos,
    experience: bool,
    state_id: u16,
    context: DropContext,
) {
    if block.name.ends_with("shulker_box") {
        return;
    }
    if let Some(table) = &block.loot_table {
        let mut props =
            Block::properties(block, state_id).map_or_else(Vec::new, |props| props.to_props());
        if block.name == "decorated_pot"
            && context.enchantment("silk_touch") == 0
            && (context.projectile
                || context.tool.as_ref().is_some_and(|tool| {
                    pumpkin_data::tag::get_tag_values(
                        pumpkin_data::tag::RegistryKey::Item,
                        "minecraft:breaks_decorated_pots",
                    )
                    .is_some_and(|keys| keys.contains(&tool.item.registry_key))
                }))
        {
            if let Some((_, v)) = props.iter_mut().find(|(k, _)| k == "cracked") {
                *v = "true".into();
            }
        }
        // The bundled location checks only require the matching half of a
        // two-block plant. An orphaned half must not roll a second drop.
        let matching_half = if let Some(matched) = context.matching_half {
            matched
        } else if matches!(block.name, "large_fern" | "tall_grass") {
            let lower = fixtures::prop(block, state_id, "half") == "lower";
            let other = pos.offset(Vector3::new(0, if lower { 1 } else { -1 }, 0));
            world
                .get_block_and_block_state(&other)
                .await
                .is_ok_and(|(b, s)| {
                    b.id == block.id
                        && fixtures::prop(&b, s.id, "half") == if lower { "upper" } else { "lower" }
                })
        } else {
            false
        };
        let rules = LootRules {
            matching_half,
            props: &props,
            context: &context,
            fortune: context.enchantment("fortune"),
        };
        for pool in table.pools.unwrap_or_default() {
            if !rules.matches(pool.conditions) {
                continue;
            }
            // All bundled 1.21.4 block pools have a single root entry.
            for _ in 0..pool.rolls.floor() as usize {
                let Some(entry) = rules.select(pool.entries) else {
                    continue;
                };
                if entry.name == "minecraft:sherds" {
                    for item in interactive::sherds(&context.copied) {
                        drop_stack(world, pos, ItemStack::new(1, item)).await;
                    }
                    continue;
                }
                let Some(item) =
                    Item::from_registry_key(entry.name.trim_start_matches("minecraft:"))
                else {
                    continue;
                };
                let mut copied = Vec::new();
                let mut count = 1;
                for function in entry
                    .functions
                    .iter()
                    .chain(pool.functions)
                    .chain(table.functions)
                {
                    if rules.matches(function.conditions) {
                        match function.action {
                            LootAction::CopyState(names) => {
                                interactive::copy_state(&mut copied, &props, names)
                            }
                            LootAction::CopyComponents(names) => {
                                interactive::copy_components(&mut copied, &context.copied, names)
                            }
                            _ => count = rules.apply(count, function),
                        }
                    }
                }
                while count > 0 {
                    let amount = count.min(item.components.max_stack_size.max(1));
                    let mut stack = ItemStack::new(amount, item.clone());
                    stack.patch.added.clone_from(&copied);
                    drop_stack(world, pos, stack).await;
                    count -= amount;
                }
            }
        }
    }

    if experience {
        let amount = context.block_xp(block);
        if amount > 0 {
            ExperienceOrbEntity::spawn(world, pos.to_f64(), amount).await;
        }
    }
}

#[allow(dead_code)]
pub(crate) async fn drop_stack(world: &Arc<World>, pos: &BlockPos, stack: ItemStack) {
    try_drop_stack(world, pos, stack).await;
}

async fn try_drop_stack(world: &Arc<World>, pos: &BlockPos, stack: ItemStack) -> bool {
    let height = EntityType::ITEM.dimension[1] / 2.0;
    let pos = Vector3::new(
        f64::from(pos.0.x) + 0.5 + rand::thread_rng().gen_range(-0.25..0.25),
        f64::from(pos.0.y) + 0.5 + rand::thread_rng().gen_range(-0.25..0.25) - f64::from(height),
        f64::from(pos.0.z) + 0.5 + rand::thread_rng().gen_range(-0.25..0.25),
    );

    let entity = world.create_entity(pos, EntityType::ITEM);
    let item_entity = Arc::new(ItemEntity::from_stack(entity, stack).await);
    if !world.spawn_entity(item_entity.clone()).await {
        return false;
    }
    item_entity.send_meta_packet().await;
    true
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

impl DropContext {
    pub(crate) fn block_xp(&self, block: &Block) -> u32 {
        if self.enchantment("silk_touch") > 0 {
            return 0;
        }
        block
            .experience
            .as_ref()
            .map_or(0, |xp| xp.experience.get().max(0) as u32)
    }

    pub(crate) fn enchantment(&self, name: &str) -> u8 {
        self.tool
            .as_ref()
            .map_or(0, |s| crate::entity::enchanting::level(s, name))
    }
}

struct LootRules<'a> {
    matching_half: bool,
    props: &'a [(String, String)],
    context: &'a DropContext,
    fortune: u8,
}

impl LootRules<'_> {
    fn survives(&self) -> bool {
        self.context
            .explosion_radius
            .is_none_or(|radius| rand::random::<f32>() < radius.max(1.).recip())
    }

    fn matches(&self, conditions: &[LootCondition]) -> bool {
        conditions.iter().all(|c| self.test(c))
    }

    fn test(&self, c: &LootCondition) -> bool {
        use LootCondition as C;
        match c {
            C::SurvivesExplosion => self.survives(),
            C::BlockStateProperty { properties } => properties
                .iter()
                .all(|&(k, v)| self.props.iter().any(|(key, value)| key == k && value == v)),
            C::Inverted(term) => !self.test(term),
            C::AnyOf(terms) => terms.iter().any(|c| self.test(c)),
            C::AllOf(terms) => self.matches(terms),
            C::RandomChance(chance) => rand::random::<f32>() < *chance,
            C::LocationCheck => self.matching_half,
            C::EntityProperties => self.context.player,
            C::SilkTouch => self.context.enchantment("silk_touch") > 0,
            C::Tool(key) => self.context.tool.as_ref().is_some_and(|stack| {
                let name = stack.item.registry_key;
                if let Some(tag) = key.strip_prefix('#') {
                    pumpkin_data::tag::get_tag_values(pumpkin_data::tag::RegistryKey::Item, tag)
                        .is_some_and(|items| items.contains(&name))
                } else {
                    name == key.trim_start_matches("minecraft:")
                }
            }),
            C::TableBonus(chances) => chances
                .get(usize::from(self.fortune))
                .or_else(|| chances.last())
                .is_some_and(|p| rand::random::<f32>() < *p),
            _ => false,
        }
    }

    fn select<'a>(&self, entries: &'a [LootPoolEntry]) -> Option<&'a ItemEntry> {
        for entry in entries {
            if !self.matches(entry.conditions.unwrap_or_default()) {
                continue;
            }
            match &entry.content {
                LootPoolEntryTypes::Item(item) => return Some(item),
                LootPoolEntryTypes::Dynamic("minecraft:sherds") => {
                    return Some(&ItemEntry {
                        name: "minecraft:sherds",
                        functions: &[],
                    });
                }
                LootPoolEntryTypes::Alternatives(alt) => {
                    if let Some(item) = self.select(alt.children) {
                        return Some(item);
                    }
                }
                _ => return None,
            }
        }
        None
    }

    fn apply(&self, count: u8, function: &LootFunction) -> u8 {
        use LootAction as A;
        let binomial =
            |trials: u8, p: f32| (0..trials).filter(|_| rand::random::<f32>() < p).count() as u8;
        let mut rng = rand::thread_rng();
        match function.action {
            A::Add(delta) => count.saturating_add_signed(delta),
            A::SetRange(min, max) => rng.gen_range(min..=max),
            A::SetBinomial(n, p) => binomial(n, p),
            A::Limit(min, max) => count.clamp(min, max),
            A::OreBonus => count.saturating_mul(rng.gen_range(0..=self.fortune + 1).max(1)),
            A::UniformBonus(n) => {
                count.saturating_add(rng.gen_range(0..=n.saturating_mul(self.fortune)))
            }
            A::BinomialBonus(n, p) => {
                count.saturating_add(binomial(n.saturating_add(self.fortune), p))
            }
            A::CopyState(_) | A::CopyComponents(_) => count,
            A::ExplosionDecay => (0..count).filter(|_| self.survives()).count() as u8,
        }
    }
}
