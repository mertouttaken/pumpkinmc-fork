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
use std::sync::Arc;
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
    b.properties(s)
        .and_then(|p| {
            p.to_props()
                .into_iter()
                .find(|(k, _)| k == "power" || k == "powered")
        })
        .map_or(0, |(_, v)| {
            if v == "true" {
                15
            } else {
                v.parse().unwrap_or(0)
            }
        })
}
fn changed(b: &Block, s: u16, n: u8) -> Option<u16> {
    let mut props = b.properties(s)?.to_props();
    for (k, v) in &mut props {
        if k == "power" {
            *v = n.to_string();
        }
        if k == "powered" {
            *v = (n > 0).to_string();
        }
    }
    Some(b.from_properties(props)?.to_state_id(b))
}
pub async fn touch(world: &Arc<World>, pos: BlockPos) {
    let Some(id) = crate::entity::ai::path::loaded_state(world, pos).await else {
        return;
    };
    if id == 0 {
        return;
    }
    if let Some(b) = Block::from_state_id(id)
        && b.name.ends_with("_pressure_plate")
        && power(&b, id) == 0
    {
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
    let mut n = world
        .players
        .read()
        .await
        .values()
        .filter(|p| {
            p.gamemode.load() != pumpkin_util::GameMode::Spectator
                && inside(&p.living_entity.entity)
        })
        .count();
    n += world
        .entities
        .read()
        .await
        .values()
        .filter(|e| (!stone || e.get_living_entity().is_some()) && inside(e.get_entity()))
        .count();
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
    if strength != power(b, state)
        && let Some(id) = changed(b, state, strength)
    {
        world
            .set_block_state(&pos, id, BlockFlags::NOTIFY_ALL)
            .await;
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
            if b.name == "daylight_detector" {
                daylight(w, b, *p, s.id, false).await;
            } else {
                refresh(w, b, *p, s.id).await;
            }
        }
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
        if b.name != "daylight_detector" && *d == BlockDirection::Up {
            power(b, s.id)
        } else {
            0
        }
    }
}

pub async fn daylight(w: &Arc<World>, b: &Block, p: BlockPos, id: u16, toggle: bool) {
    use crate::block::fixtures::{prop, state};
    let inverted = (prop(b, id, "inverted") == "true") ^ toggle;
    let day = w.level_time.lock().await.query_daytime().rem_euclid(24000) as f64;
    let sun = ((day - 6000.) * std::f64::consts::TAU / 24000.).cos();
    let blocked = w
        .get_top_block(pumpkin_util::math::vector2::Vector2::new(p.0.x, p.0.z))
        .await
        > p.0.y;
    let sky = if blocked {
        0
    } else {
        (4. + (sun * 2. + 0.5).clamp(0., 1.) * 11.).round() as u8
    };
    let strength = if inverted {
        15 - sky
    } else {
        (f64::from(sky) * (sun.max(0.) * 0.6 + 0.4)).round() as u8
    };
    let next = state(
        b,
        id,
        &[
            ("inverted", if inverted { "true" } else { "false" }),
            ("power", &strength.to_string()),
        ],
    );
    if next != id {
        w.set_block_state(&p, next, BlockFlags::NOTIFY_ALL).await;
    }
    if !w.is_block_tick_scheduled(&p, b).await {
        w.schedule_block_tick(b, p, 20, TickPriority::Normal).await;
    }
}
