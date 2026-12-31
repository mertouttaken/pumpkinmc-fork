use std::sync::Arc;

use async_trait::async_trait;
use pumpkin_data::{
    block::Block,
    item::Item,
    sound::{Sound, SoundCategory},
};
use pumpkin_macros::pumpkin_block;
use pumpkin_util::math::position::BlockPos;

use crate::{
    block::{
        fixtures::{prop, state},
        pumpkin_block::PumpkinBlock,
        registry::BlockActionResult,
    },
    entity::player::Player,
    server::Server,
    world::{BlockFlags, World},
};

use super::block_receives_redstone_power;

#[pumpkin_block("minecraft:note_block")]
pub struct NoteBlock;

fn instrument_for_below(name: &str) -> (&'static str, Sound) {
    if name.ends_with("_planks")
        || name.ends_with("_log")
        || name.ends_with("_wood")
        || matches!(
            name,
            "chest" | "trapped_chest" | "crafting_table" | "barrel" | "bookshelf" | "note_block"
        )
    {
        return ("bass", Sound::BlockNoteBlockBass);
    }
    if name.ends_with("_wool") {
        return ("guitar", Sound::BlockNoteBlockGuitar);
    }
    if name.contains("glass") || name == "sea_lantern" || name == "beacon" {
        return ("hat", Sound::BlockNoteBlockHat);
    }
    if matches!(name, "sand" | "red_sand" | "gravel" | "concrete_powder")
        || name.ends_with("_concrete_powder")
    {
        return ("snare", Sound::BlockNoteBlockSnare);
    }
    match name {
        "gold_block" => ("bell", Sound::BlockNoteBlockBell),
        "clay" => ("flute", Sound::BlockNoteBlockFlute),
        "packed_ice" => ("chime", Sound::BlockNoteBlockChime),
        "bone_block" => ("xylophone", Sound::BlockNoteBlockXylophone),
        "iron_block" => ("iron_xylophone", Sound::BlockNoteBlockIronXylophone),
        "soul_sand" => ("cow_bell", Sound::BlockNoteBlockCowBell),
        "pumpkin" => ("didgeridoo", Sound::BlockNoteBlockDidgeridoo),
        "emerald_block" => ("bit", Sound::BlockNoteBlockBit),
        "hay_block" => ("banjo", Sound::BlockNoteBlockBanjo),
        "glowstone" => ("pling", Sound::BlockNoteBlockPling),
        "stone" | "cobblestone" | "obsidian" | "bedrock" | "netherrack" | "deepslate"
        | "blackstone" | "bricks" => ("basedrum", Sound::BlockNoteBlockBasedrum),
        _ => ("harp", Sound::BlockNoteBlockHarp),
    }
}

async fn play_note(world: &Arc<World>, pos: &BlockPos) -> (&'static str, bool) {
    let below_name = world.get_block(&pos.down()).await.map_or("air", |b| b.name);
    let (inst_name, sound) = instrument_for_below(below_name);
    if !world.get_block_state(&pos.up()).await.is_ok_and(|s| s.air) {
        return (inst_name, false);
    }
    world
        .play_block_sound(sound, SoundCategory::Records, *pos)
        .await;
    // Notify nearby Allays within 16 blocks so note-block item sorters work cleanly.
    let center = pos.0.to_f64().add_raw(0.5, 0.5, 0.5);
    let allays: Vec<_> = {
        let entities = world.entities.read().await;
        if entities.allays().is_empty() {
            Vec::new()
        } else {
            entities
                .allays()
                .iter()
                .filter_map(|uuid| entities.get(uuid))
                .filter(|e| {
                    e.get_living_entity().is_some_and(|l| l.health.load() > 0.0)
                        && e.get_entity().pos.load().squared_distance_to_vec(center) <= 256.0
                })
                .cloned()
                .collect()
        }
    };
    for allay in allays {
        if let Some(m) = allay.mob() {
            m.animal.lock().await.liked_noteblock = Some((*pos, 600));
        }
    }
    (inst_name, true)
}

async fn tune_and_play(world: &Arc<World>, block: &Block, pos: BlockPos) {
    if !pumpkin_config::advanced_config()
        .redstone
        .note_block_enabled
    {
        return;
    }
    let Ok(cur) = world.get_block_state(&pos).await else {
        return;
    };
    let note = prop(block, cur.id, "note").parse::<u8>().unwrap_or(0);
    let next_note = (note + 1) % 25;
    let (inst_name, _) = play_note(world, &pos).await;
    let next = state(
        block,
        cur.id,
        &[("note", &next_note.to_string()), ("instrument", inst_name)],
    );
    world
        .set_block_state(&pos, next, BlockFlags::NOTIFY_ALL)
        .await;
}

#[async_trait]
impl PumpkinBlock for NoteBlock {
    async fn normal_use(
        &self,
        block: &Block,
        _player: &Player,
        location: BlockPos,
        _server: &Server,
        world: &Arc<World>,
    ) {
        tune_and_play(world, block, location).await;
    }

    async fn use_with_item(
        &self,
        block: &Block,
        _player: &Player,
        location: BlockPos,
        _item: &Item,
        _server: &Server,
        world: &Arc<World>,
    ) -> BlockActionResult {
        tune_and_play(world, block, location).await;
        BlockActionResult::Consume
    }

    async fn on_neighbor_update(
        &self,
        world: &Arc<World>,
        block: &Block,
        pos: &BlockPos,
        _source_block: &Block,
        _notify: bool,
    ) {
        if !pumpkin_config::advanced_config()
            .redstone
            .note_block_enabled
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
        if powered == was_powered {
            return;
        }
        let inst_name = if powered {
            play_note(world, pos).await.0
        } else {
            let below_name = world.get_block(&pos.down()).await.map_or("air", |b| b.name);
            instrument_for_below(below_name).0
        };
        let next = state(
            &cur_block,
            cur_state.id,
            &[
                ("powered", if powered { "true" } else { "false" }),
                ("instrument", inst_name),
            ],
        );
        world
            .set_block_state(pos, next, BlockFlags::NOTIFY_LISTENERS)
            .await;
    }
}
