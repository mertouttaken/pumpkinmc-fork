use crate::{
    block::{
        pumpkin_block::{BlockMetadata, PumpkinBlock},
        registry::BlockRegistry,
    },
    world::{BlockFlags, World},
};
use async_trait::async_trait;
use pumpkin_data::block::{Block, BlockState};
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::{block::BlockDirection, chunk::TickPriority};
use std::sync::{Arc, LazyLock};

static UNPOWERED_PLATE_STATES: LazyLock<Box<[bool]>> = LazyLock::new(|| {
    let mut table = Vec::new();
    for block_id in 0..=u16::MAX {
        let Some(block) = Block::from_id(block_id) else {
            continue;
        };
        if !block.name.ends_with("_pressure_plate") {
            continue;
        }
        for state in block.states {
            let idx = usize::from(state.id);
            if idx >= table.len() {
                table.resize(idx + 1, false);
            }
            table[idx] = power(&block, state.id) == 0;
        }
    }
    table.into_boxed_slice()
});

#[inline]
pub fn is_unpowered_plate(state_id: u16) -> bool {
    UNPOWERED_PLATE_STATES
        .get(usize::from(state_id))
        .copied()
        .unwrap_or(false)
}
struct Plate(&'static str);
pub fn register(registry: &mut BlockRegistry) {
    for id in [
        "stone_pressure_plate",
        "polished_blackstone_pressure_plate",
        "light_weighted_pressure_plate",
        "heavy_weighted_pressure_plate",
        "oak_pressure_plate",
        "spruce_pressure_plate",
        "birch_pressure_plate",
        "jungle_pressure_plate",
        "acacia_pressure_plate",
        "cherry_pressure_plate",
        "dark_oak_pressure_plate",
        "pale_oak_pressure_plate",
        "mangrove_pressure_plate",
        "bamboo_pressure_plate",
        "crimson_pressure_plate",
        "warped_pressure_plate",
    ] {
        registry.register(Plate(id));
    }
}
impl BlockMetadata for Plate {
    fn namespace(&self) -> &'static str {
        "minecraft"
    }
    fn id(&self) -> &'static str {
        self.0
    }
}
fn power(b: &Block, s: u16) -> u8 {
    match b.property_value(s, "powered") {
        Some("true") => 15,
        Some(_) => 0,
        None => b
            .property_value(s, "power")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0),
    }
}

fn changed(b: &Block, s: u16, n: u8) -> Option<u16> {
    const LEVELS: [&str; 16] = [
        "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15",
    ];
    b.with_property_values(
        s,
        &[
            ("power", LEVELS[usize::from(n)]),
            ("powered", if n > 0 { "true" } else { "false" }),
        ],
    )
}
pub async fn touch_state(world: &Arc<World>, pos: BlockPos, id: u16) {
    if !is_unpowered_plate(id) {
        return;
    }
    if let Some(b) = Block::from_state_id(id) {
        refresh(world, &b, pos, id).await;
    }
}
async fn refresh(world: &Arc<World>, b: &Block, pos: BlockPos, state: u16) {
    let stone = matches!(
        b.name,
        "stone_pressure_plate" | "polished_blackstone_pressure_plate"
    );
    let inside = |e: &crate::entity::Entity| {
        let p = e.pos.load();
        let d = p.y - f64::from(pos.0.y);
        (0.0..0.25).contains(&d)
            && (p.x - f64::from(pos.0.x) - 0.5).abs() < 0.4375 + f64::from(e.width()) / 2.
            && (p.z - f64::from(pos.0.z) - 0.5).abs() < 0.4375 + f64::from(e.width()) / 2.
    };
    // Once saturated, additional occupants cannot affect the output.
    let limit = match b.name {
        "heavy_weighted_pressure_plate" => 141,
        "light_weighted_pressure_plate" => 15,
        _ => 1,
    };
    let mut n = world
        .players
        .read()
        .await
        .values()
        .filter(|p| {
            p.gamemode.load() != pumpkin_util::GameMode::Spectator
                && inside(&p.living_entity.entity)
        })
        .take(limit)
        .count();
    if n < limit {
        n += world
            .entities
            .read()
            .await
            .values()
            .filter(|e| (!stone || e.get_living_entity().is_some()) && inside(e.get_entity()))
            .take(limit - n)
            .count();
    }
    let strength = match b.name {
        "heavy_weighted_pressure_plate" => n.div_ceil(10).min(15) as u8,
        "light_weighted_pressure_plate" => n.min(15) as u8,
        _ => {
            if n > 0 {
                15
            } else {
                0
            }
        }
    };
    if strength != power(b, state) {
        let Some(id) = changed(b, state, strength) else {
            return;
        };
        if !world
            .replace_block_state(&pos, state, id, BlockFlags::NOTIFY_ALL)
            .await
        {
            return;
        }
        world
            .update_neighbors(&pos.offset(BlockDirection::Down.to_offset()), None)
            .await;
    }
    if strength > 0 {
        world
            .schedule_block_tick(
                b,
                pos,
                if b.name.contains("weighted") { 10 } else { 20 },
                TickPriority::Normal,
            )
            .await;
    }
}
#[async_trait]
impl PumpkinBlock for Plate {
    async fn on_scheduled_tick(&self, w: &Arc<World>, b: &Block, p: &BlockPos) {
        if let Ok((now, s)) = w.get_block_and_block_state(p).await
            && now.id == b.id
        {
            refresh(w, b, *p, s.id).await;
        }
    }
    fn can_emit_redstone_power(&self) -> bool {
        true
    }
    async fn emits_redstone_power(&self, _: &Block, _: &BlockState, _: &BlockDirection) -> bool {
        true
    }
    async fn get_weak_redstone_power(
        &self,
        b: &Block,
        _: &World,
        _: &BlockPos,
        s: &BlockState,
        _: &BlockDirection,
    ) -> u8 {
        power(b, s.id)
    }
    async fn get_strong_redstone_power(
        &self,
        b: &Block,
        _: &World,
        _: &BlockPos,
        s: &BlockState,
        d: &BlockDirection,
    ) -> u8 {
        if *d == BlockDirection::Up {
            power(b, s.id)
        } else {
            0
        }
    }
}
