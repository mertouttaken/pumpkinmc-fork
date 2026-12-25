//! Brushable block NBT, structure-specific archaeology loot, and gradual dust decay.
use super::{Stack, prop, state};
use crate::world::{BlockFlags, World};
use pumpkin_data::{
    block::Block,
    item::Item,
    sound::{Sound, SoundCategory},
};
use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::{block::BlockDirection, item::ItemStack};
use serde::{Deserialize, Serialize};
use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    sync::Arc,
};

#[derive(Clone, Serialize, Deserialize, Default)]
pub(crate) struct Brush {
    #[serde(default)]
    pub(crate) loot_table: Option<String>,
    #[serde(default)]
    pub(crate) loot_seed: Option<i64>,
    #[serde(default)]
    pub(crate) item: Option<Stack>,
    // Retain the validated Java representation. The internal patch is a wire format.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    item_nbt: Vec<u8>,
    #[serde(default)]
    pub(crate) progress: u8,
    #[serde(default)]
    pub(crate) decay_ticks: u8,
    #[serde(default)]
    pub(crate) hit_direction: Option<i32>,
}

const DESERT_WELL: &[(&str, u32)] = &[
    ("arms_up_pottery_sherd", 2),
    ("brewer_pottery_sherd", 2),
    ("brick", 2),
    ("stick", 2),
    ("suspicious_stew", 2),
    ("emerald", 1),
];

const DESERT_PYRAMID: &[(&str, u32)] = &[
    ("archer_pottery_sherd", 1),
    ("miner_pottery_sherd", 1),
    ("prize_pottery_sherd", 1),
    ("skull_pottery_sherd", 1),
    ("diamond", 1),
    ("tnt", 1),
    ("gunpowder", 1),
    ("emerald", 1),
];

const OCEAN_RUIN_COLD: &[(&str, u32)] = &[
    ("blade_pottery_sherd", 1),
    ("explorer_pottery_sherd", 1),
    ("mourner_pottery_sherd", 1),
    ("plenty_pottery_sherd", 1),
    ("iron_axe", 1),
    ("emerald", 2),
    ("wheat", 2),
    ("wooden_hoe", 2),
    ("coal", 2),
    ("gold_nugget", 2),
];

const OCEAN_RUIN_WARM: &[(&str, u32)] = &[
    ("angler_pottery_sherd", 1),
    ("shelter_pottery_sherd", 1),
    ("snort_pottery_sherd", 1),
    ("sniffer_egg", 1),
    ("iron_axe", 1),
    ("emerald", 2),
    ("wheat", 2),
    ("wooden_hoe", 2),
    ("coal", 2),
    ("gold_nugget", 2),
];

const TRAIL_RUINS_COMMON: &[(&str, u32)] = &[
    ("emerald", 2),
    ("wheat", 2),
    ("wooden_hoe", 2),
    ("clay_ball", 2),
    ("brick", 2),
    ("yellow_dye", 2),
    ("blue_dye", 2),
    ("light_blue_dye", 2),
    ("white_dye", 2),
    ("orange_dye", 2),
    ("red_candle", 2),
    ("green_candle", 2),
    ("purple_candle", 2),
    ("brown_candle", 2),
    ("magenta_stained_glass_pane", 1),
    ("pink_stained_glass_pane", 1),
    ("blue_stained_glass_pane", 1),
    ("light_blue_stained_glass_pane", 1),
    ("red_stained_glass_pane", 1),
    ("yellow_stained_glass_pane", 1),
    ("purple_stained_glass_pane", 1),
    ("spruce_hanging_sign", 1),
    ("oak_hanging_sign", 1),
    ("gold_nugget", 1),
    ("coal", 1),
    ("wheat_seeds", 1),
    ("beetroot_seeds", 1),
    ("dead_bush", 1),
    ("flower_pot", 1),
    ("string", 1),
    ("lead", 1),
];

const TRAIL_RUINS_RARE: &[(&str, u32)] = &[
    ("burn_pottery_sherd", 1),
    ("danger_pottery_sherd", 1),
    ("friend_pottery_sherd", 1),
    ("heart_pottery_sherd", 1),
    ("heartbreak_pottery_sherd", 1),
    ("howl_pottery_sherd", 1),
    ("sheaf_pottery_sherd", 1),
    ("wayfinder_armor_trim_smithing_template", 1),
    ("raiser_armor_trim_smithing_template", 1),
    ("shaper_armor_trim_smithing_template", 1),
    ("host_armor_trim_smithing_template", 1),
    ("music_disc_relic", 1),
];

pub(crate) fn stage(progress: u8) -> u8 {
    match progress {
        0 => 0,
        1..=2 => 1,
        3..=5 => 2,
        _ => 3,
    }
}

fn default_table(block_name: &str, biome: Option<&str>) -> &'static str {
    if block_name == "suspicious_sand" {
        match biome {
            Some("desert") => "archaeology/desert_pyramid",
            _ => "archaeology/ocean_ruin_warm",
        }
    } else {
        match biome {
            Some("cold_ocean" | "deep_cold_ocean" | "frozen_ocean" | "deep_frozen_ocean") => {
                "archaeology/ocean_ruin_cold"
            }
            _ => "archaeology/trail_ruins_common",
        }
    }
}

fn entries_for(table: &str, block_name: &str) -> &'static [(&'static str, u32)] {
    match table.trim_start_matches("minecraft:") {
        "archaeology/desert_well" => DESERT_WELL,
        "archaeology/desert_pyramid" => DESERT_PYRAMID,
        "archaeology/ocean_ruin_cold" => OCEAN_RUIN_COLD,
        "archaeology/ocean_ruin_warm" => OCEAN_RUIN_WARM,
        "archaeology/trail_ruins_common" => TRAIL_RUINS_COMMON,
        "archaeology/trail_ruins_rare" => TRAIL_RUINS_RARE,
        _ if block_name == "suspicious_sand" => OCEAN_RUIN_WARM,
        _ => TRAIL_RUINS_COMMON,
    }
}

fn roll(table: &str, seed: u64, pos: BlockPos, block_name: &str) -> Option<ItemStack> {
    let entries = entries_for(table, block_name);
    let total: u64 = entries.iter().map(|(_, w)| u64::from(*w)).sum();
    if total == 0 {
        return None;
    }
    let mut hasher = DefaultHasher::new();
    (seed, pos, table, block_name).hash(&mut hasher);
    let mut pick = hasher.finish() % total;
    for (key, weight) in entries {
        let w = u64::from(*weight);
        if pick < w {
            return Item::from_registry_key(key).map(|item| ItemStack::new(1, item));
        }
        pick -= w;
    }
    None
}

pub(crate) fn from_nbt(tag: &NbtCompound) -> Option<Brush> {
    if let Some(id) = tag.get_string("id")
        && !matches!(id.as_str(), "brushable_block" | "minecraft:brushable_block")
    {
        return None;
    }
    let loot_table = match tag.get_string("LootTable") {
        Some(s) if s.len() <= 256 => Some(s.trim_start_matches("minecraft:").to_owned()),
        Some(_) => return None,
        None => None,
    };
    let loot_seed = tag
        .get_long("LootTableSeed")
        .or_else(|| tag.get_int("LootTableSeed").map(i64::from));
    let mut item_nbt = Vec::new();
    let item = if let Some(item_tag) = tag.get_compound("item") {
        let parsed = crate::server::furnaces::import_stack(item_tag)?;
        item_nbt = pumpkin_nbt::Nbt::new(String::new(), item_tag.clone())
            .write_unnamed()
            .to_vec();
        Some(Stack::full(&parsed))
    } else {
        None
    };
    if loot_table.is_none() && loot_seed.is_none() && item.is_none() {
        return None;
    }
    Some(Brush {
        loot_table,
        loot_seed,
        item,
        item_nbt,
        progress: 0,
        decay_ticks: 0,
        hit_direction: None,
    })
}

impl Brush {
    fn item_tag(&self) -> Option<NbtCompound> {
        if !self.item_nbt.is_empty() {
            return pumpkin_nbt::Nbt::read_unnamed(
                &mut pumpkin_nbt::deserializer::NbtReadHelper::new(self.item_nbt.as_slice()),
            )
            .ok()
            .map(|n| n.root_tag);
        }
        let stack = self.item.as_ref()?.get()?;
        let mut item = NbtCompound::new();
        item.put_string("id", format!("minecraft:{}", stack.item.registry_key));
        item.put_int("count", i32::from(stack.item_count.max(1)));
        Some(item)
    }
    pub(crate) fn block_entity_nbt(&self) -> Option<NbtCompound> {
        let mut tag = NbtCompound::new();
        tag.put("item", NbtTag::Compound(self.item_tag()?));
        if let Some(face) = self.hit_direction {
            tag.put_int("hit_direction", face);
        }
        Some(tag)
    }

    pub(crate) fn empty_nbt() -> NbtCompound {
        let mut tag = NbtCompound::new();
        tag.put("item", NbtTag::Compound(NbtCompound::new()));
        tag
    }

    pub(crate) fn pick_nbt(&self) -> Option<NbtCompound> {
        if self.loot_table.is_none() && self.loot_seed.is_none() && self.item.is_none() {
            return None;
        }
        let mut tag = NbtCompound::new();
        tag.put_string("id", "minecraft:brushable_block".into());
        if let Some(table) = &self.loot_table {
            tag.put_string("LootTable", table.clone());
        }
        if let Some(seed) = self.loot_seed {
            tag.put_long("LootTableSeed", seed);
        }
        if let Some(item) = self.item_tag() {
            tag.put("item", NbtTag::Compound(item));
        }
        Some(tag)
    }
}

pub(crate) struct StrokeOutcome {
    pub(crate) done: bool,
    pub(crate) drop_item: Option<ItemStack>,
    pub(crate) drop_pos: BlockPos,
}

fn face_offset(face: i32) -> BlockDirection {
    match face {
        0 => BlockDirection::Down,
        1 => BlockDirection::Up,
        2 => BlockDirection::North,
        3 => BlockDirection::South,
        4 => BlockDirection::West,
        _ => BlockDirection::East,
    }
}

impl World {
    async fn brush_biome(&self, pos: BlockPos) -> Option<String> {
        let (chunk, _) = pos.chunk_and_chunk_relative_position();
        let section = usize::try_from(pos.0.y.div_euclid(16) + 4).ok()?;
        self.admin
            .read()
            .await
            .chunk_biomes
            .get(&chunk)
            .and_then(|ids| ids.get(section))
            .and_then(|id| pumpkin_registry::SYNCED_REGISTRIES.biome_name(*id))
            .map(|name| name.trim_start_matches("minecraft:").to_owned())
    }

    async fn broadcast_brush_nbt(&self, pos: BlockPos, kind: i32, tag: NbtCompound) {
        self.invalidate_chunk_cache(pos.chunk_and_chunk_relative_position().0);
        let data = pumpkin_nbt::Nbt::new(String::new(), tag).write_unnamed();
        self.broadcast_packet_all(&pumpkin_protocol::client::play::CBlockEntityData::new(
            pos,
            kind.into(),
            data.to_vec().into_boxed_slice(),
        ))
        .await;
    }

    pub(crate) async fn brush_stroke(
        self: &Arc<Self>,
        pos: BlockPos,
        face: i32,
    ) -> Option<StrokeOutcome> {
        let Ok((block, current)) = self.get_block_and_block_state(&pos).await else {
            return None;
        };
        if !matches!(block.name, "suspicious_sand" | "suspicious_gravel") {
            return None;
        }
        let sand = block.name == "suspicious_sand";
        let biome = self.brush_biome(pos).await;
        let world_seed = self.level.seed.0;

        let step = self
            .edit_device(pos, block.name, |s, id| {
                let b = s.brush.get_or_insert_with(Brush::default);
                if b.item.is_none() {
                    let table = b
                        .loot_table
                        .as_deref()
                        .unwrap_or_else(|| default_table(block.name, biome.as_deref()));
                    let seed = b
                        .loot_seed
                        .filter(|&v| v != 0)
                        .map_or(world_seed, |v| v as u64);
                    let rolled = roll(table, seed, pos, block.name)?;
                    b.item = Some(Stack::single(&rolled));
                }
                let item = b.item.as_ref()?.get()?;
                // The countdown advances once per loaded world tick, independently
                // of how many players hold a brush on this block.
                if b.decay_ticks > 30 {
                    return Some(None);
                }
                if b.progress >= 10 {
                    return None;
                }
                b.progress += 1;
                b.decay_ticks = 40;
                b.hit_direction = Some(face);
                let done = b.progress >= 10;
                let next = if done {
                    if sand {
                        Block::SAND.default_state_id
                    } else {
                        Block::GRAVEL.default_state_id
                    }
                } else {
                    state(&block, id, &[("dusted", &stage(b.progress).to_string())])
                };
                let nbt = (!done).then(|| b.block_entity_nbt()).flatten();
                Some(Some((id, next, item, done, nbt)))
            })
            .await
            .flatten()?;

        let Some((old_id, next_id, item, done, nbt)) = step else {
            return Some(StrokeOutcome {
                done: false,
                drop_item: None,
                drop_pos: pos,
            });
        };
        if next_id != old_id {
            if !self
                .replace_block_state(&pos, old_id, next_id, BlockFlags::NOTIFY_ALL)
                .await
            {
                self.edit_device(pos, block.name, |s, _| {
                    if let Some(b) = s.brush.as_mut() {
                        b.progress = b.progress.saturating_sub(1);
                        b.decay_ticks = if b.progress == 0 { 0 } else { 30 };
                    }
                })
                .await;
                return None;
            }
        } else if self.get_block_state_id(&pos).await.ok() != Some(old_id) {
            return None;
        }

        if let (Some(kind), Some(tag)) = (current.block_entity_type, nbt) {
            self.broadcast_brush_nbt(pos, kind as i32, tag).await;
        }

        let sound = match (sand, done) {
            (true, false) => Sound::ItemBrushBrushingSand,
            (false, false) => Sound::ItemBrushBrushingGravel,
            (true, true) => Sound::ItemBrushBrushingSandComplete,
            _ => Sound::ItemBrushBrushingGravelComplete,
        };
        self.play_block_sound(sound, SoundCategory::Blocks, pos)
            .await;

        let candidate = pos.offset(face_offset(face).to_offset());
        let drop_pos = if self
            .get_block_state(&candidate)
            .await
            .is_ok_and(|s| s.collision_shapes.is_empty())
        {
            candidate
        } else {
            pos.up()
        };

        Some(StrokeOutcome {
            done,
            drop_item: done.then_some(item),
            drop_pos,
        })
    }

    pub(crate) async fn brush_tick(self: &Arc<Self>, pos: BlockPos, b: &Block) {
        let update = self
            .edit_device(pos, b.name, |s, id| {
                let brush = s.brush.as_mut()?;
                if brush.progress == 0 {
                    return None;
                }
                if brush.decay_ticks > 1 {
                    brush.decay_ticks -= 1;
                    return None;
                }
                let prev_stage = prop(b, id, "dusted").parse::<u8>().unwrap_or(0);
                brush.progress = brush.progress.saturating_sub(2);
                brush.decay_ticks = if brush.progress > 0 { 4 } else { 0 };
                let next_stage = stage(brush.progress);
                if brush.progress == 0 {
                    brush.hit_direction = None;
                }
                if next_stage == prev_stage && brush.progress > 0 {
                    return None;
                }
                let next_id = state(b, id, &[("dusted", &next_stage.to_string())]);
                let nbt = if brush.progress == 0 {
                    Some(Brush::empty_nbt())
                } else {
                    brush.block_entity_nbt()
                };
                Some((id, next_id, nbt))
            })
            .await
            .flatten();

        let Some((old_id, next_id, nbt)) = update else {
            return;
        };
        if next_id != old_id
            && !self
                .replace_block_state(&pos, old_id, next_id, BlockFlags::NOTIFY_ALL)
                .await
        {
            return;
        }
        if let Some(tag) = nbt
            && let Ok(st) = self.get_block_state(&pos).await
            && let Some(kind) = st.block_entity_type
        {
            self.broadcast_brush_nbt(pos, kind as i32, tag).await;
        }
    }
}
