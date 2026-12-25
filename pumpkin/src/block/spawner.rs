use crate::{
    entity::{mob, player::Player},
    world::World,
};
use pumpkin_data::entity::EntityType;
use pumpkin_protocol::{
    client::play::{CBlockEntityData, CWorldEvent},
    codec::var_int::VarInt,
};
use pumpkin_util::{Difficulty, GameMode, math::position::BlockPos};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, io, sync::Arc};

#[derive(Serialize, Deserialize, Clone)]
pub struct Spawner {
    pos: [i32; 3],
    pub(crate) kind: String,
    delay: i16,
}
pub type Spawners = HashMap<BlockPos, Spawner>;
const FILE: &str = "pumpkin-spawners-v1.json";
pub fn load() -> io::Result<Spawners> {
    let path = pumpkin_config::BASIC_CONFIG.get_world_path().join(FILE);
    let data = match fs::read(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Spawners::new()),
        v => v?,
    };
    let entries: Vec<Spawner> = serde_json::from_slice(&data)?;
    let mut all = Spawners::new();
    for s in entries {
        let [x, y, z] = s.pos;
        all.insert(BlockPos::new(x, y, z), s);
    }
    Ok(all)
}
impl Spawner {
    fn packet(&self, pos: BlockPos) -> CBlockEntityData {
        #[derive(Serialize)]
        struct Mob {
            id: String,
        }
        #[derive(Serialize)]
        struct Data {
            entity: Mob,
        }
        #[allow(non_snake_case)]
        #[derive(Serialize)]
        struct Tag {
            Delay: i16,
            SpawnData: Data,
            MinSpawnDelay: i16,
            MaxSpawnDelay: i16,
            SpawnCount: i16,
            MaxNearbyEntities: i16,
            RequiredPlayerRange: i16,
            SpawnRange: i16,
        }
        let cfg = &pumpkin_config::advanced_config().spawner;
        let mut bytes = vec![];
        pumpkin_nbt::serializer::to_bytes_unnamed(
            &Tag {
                Delay: self.delay,
                SpawnData: Data {
                    entity: Mob {
                        id: format!("minecraft:{}", self.kind),
                    },
                },
                MinSpawnDelay: cfg.min_spawn_delay,
                MaxSpawnDelay: cfg.max_spawn_delay,
                SpawnCount: cfg.spawn_count,
                MaxNearbyEntities: cfg.max_nearby_entities,
                RequiredPlayerRange: cfg.required_player_range,
                SpawnRange: cfg.spawn_range,
            },
            &mut bytes,
        )
        .expect("spawner tag");
        CBlockEntityData::new(
            pos,
            VarInt(pumpkin_macros::block_entity!("mob_spawner") as i32),
            bytes.into_boxed_slice(),
        )
    }
}
impl World {
    pub async fn configure_spawner(&self, p: BlockPos, t: EntityType) {
        let spawner = Spawner {
            pos: [p.0.x, p.0.y, p.0.z],
            kind: t.resource_name.into(),
            delay: 20,
        };
        let packet = spawner.packet(p);
        self.spawners.lock().await.insert(p, spawner);
        self.broadcast_packet_all(&packet).await;
    }
    pub async fn save_spawners(&self) -> io::Result<()> {
        let path = pumpkin_config::BASIC_CONFIG.get_world_path().join(FILE);
        let all = self.spawners.lock().await;
        if all.is_empty() && !path.exists() {
            return Ok(());
        }
        let bytes = serde_json::to_vec(&all.values().collect::<Vec<_>>())?;
        drop(all);
        pumpkin_world::data::write_bytes_atomic(&path, &bytes)
    }
    pub async fn tick_spawners(self: &Arc<Self>) {
        use rand::Rng;
        let cfg = &pumpkin_config::advanced_config().spawner;
        let tick_rate = pumpkin_config::advanced_config()
            .performance
            .mob_spawner_tick_rate as i16;
        let players: Vec<_> = {
            if self.spawners.lock().await.is_empty() {
                return;
            }
            self.players
                .read()
                .await
                .values()
                .filter(|p| {
                    p.gamemode.load() != GameMode::Spectator && p.living_entity.health.load() > 0.
                })
                .map(|p| p.position())
                .collect()
        };
        if players.is_empty() {
            return;
        }
        let next_delay = || {
            if cfg.max_spawn_delay == cfg.min_spawn_delay {
                cfg.min_spawn_delay
            } else {
                rand::thread_rng().gen_range(cfg.min_spawn_delay..cfg.max_spawn_delay)
            }
        };
        let req_range_sq = f64::from(cfg.required_player_range).powi(2);
        let mut ready = vec![];
        for (&pos, s) in self.spawners.lock().await.iter_mut() {
            let center = pos.0.to_f64().add_raw(0.5, 0.5, 0.5);
            if !players
                .iter()
                .any(|p| p.squared_distance_to_vec(center) < req_range_sq)
            {
                continue;
            }
            if s.delay == -1 {
                s.delay = next_delay();
            }
            if s.delay > 0 {
                s.delay = (s.delay - tick_rate).max(0);
                continue;
            }
            ready.push((pos, s.kind.clone()));
        }
        if ready.is_empty() {
            return;
        }
        // Snapshot live mob positions once per tick across all ready spawners.
        let mut live_mobs: Vec<(EntityType, pumpkin_util::math::vector3::Vector3<f64>)> = self
            .entities
            .read()
            .await
            .values()
            .filter(|e| e.mob().is_some())
            .map(|e| {
                let ent = e.get_entity();
                (ent.entity_type, ent.pos.load())
            })
            .collect();
        let daytime = self.level_time.lock().await.query_daytime();
        let difficulty = self.current_difficulty();
        let ignore_light = pumpkin_config::advanced_config()
            .entities
            .spawner_ignore_light_level;
        for (pos, name) in ready {
            if !crate::entity::ai::path::loaded_state(self, pos)
                .await
                .and_then(pumpkin_data::block::Block::from_state_id)
                .is_some_and(|b| b.name == "spawner")
            {
                continue;
            }
            let Some(kind) = mob_kind(&name) else {
                continue;
            };
            let hostile = matches!(
                name.as_str(),
                "zombie"
                    | "skeleton"
                    | "creeper"
                    | "spider"
                    | "cave_spider"
                    | "silverfish"
                    | "blaze"
                    | "slime"
                    | "witch"
                    | "enderman"
                    | "drowned"
                    | "husk"
                    | "stray"
                    | "wither_skeleton"
                    | "magma_cube"
                    | "zombie_villager"
            );
            if hostile && difficulty == Difficulty::Peaceful {
                continue;
            }
            let center = pos.0.to_f64().add_raw(0.5, 0.5, 0.5);
            let extent = f64::from(cfg.spawn_range) + 0.5;
            let near: Vec<_> = live_mobs
                .iter()
                .filter(|(t, v)| {
                    *t == kind
                        && (v.x - center.x).abs() <= extent
                        && (v.z - center.z).abs() <= extent
                        && (v.y - center.y).abs() <= extent
                })
                .map(|(_, v)| *v)
                .collect();
            let mut count = near.len();
            let mut occupied = near;
            let mut spawned = false;
            for _ in 0..cfg.spawn_count {
                if count >= cfg.max_nearby_entities as usize {
                    break;
                }
                let offset =
                    || (rand::random::<f64>() - rand::random::<f64>()) * f64::from(cfg.spawn_range);
                let point = pos.0.to_f64().add_raw(
                    0.5 + offset(),
                    f64::from(rand::thread_rng().gen_range(-1..=1)),
                    0.5 + offset(),
                );
                let p = BlockPos::new(
                    point.x.floor() as i32,
                    point.y as i32,
                    point.z.floor() as i32,
                );
                if occupied
                    .iter()
                    .chain(players.iter())
                    .any(|v| v.squared_distance_to_vec(point) < 1.)
                {
                    continue;
                }
                let mut free = true;
                for y in 0..(kind.dimension[1].ceil() as i32).max(1) {
                    if !crate::entity::ai::path::loaded_state(
                        self,
                        BlockPos::new(p.0.x, p.0.y + y, p.0.z),
                    )
                    .await
                    .and_then(pumpkin_world::block::registry::get_state_by_state_id)
                    .is_some_and(|s| s.air)
                    {
                        free = false;
                        break;
                    }
                }
                if !free {
                    continue;
                }
                if hostile
                    && !ignore_light
                    && matches!(
                        name.as_str(),
                        "zombie"
                            | "skeleton"
                            | "creeper"
                            | "spider"
                            | "cave_spider"
                            | "witch"
                            | "enderman"
                            | "zombie_villager"
                    )
                    && !(12542..=23459).contains(&daytime)
                    && self
                        .loaded_top_block(pumpkin_util::math::vector2::Vector2::new(p.0.x, p.0.z))
                        .await
                        .is_none_or(|top| top < p.0.y)
                {
                    continue;
                }
                let ev = crate::plugin::emit(crate::plugin::gameplay::SpawnerSpawnEvent {
                    spawner: pos,
                    kind: kind.resource_name,
                    position: point,
                    cancelled: false,
                })
                .await;
                if ev.cancelled {
                    continue;
                }
                let spawned_mob = mob::from_type(kind, point, self).await;
                if let Some(m) = spawned_mob.mob() {
                    m.from_spawner
                        .store(true, std::sync::atomic::Ordering::Relaxed);
                }
                if !self.spawn_entity(spawned_mob).await {
                    break;
                }
                live_mobs.push((kind, point));
                occupied.push(point);
                count += 1;
                spawned = true;
            }
            if spawned || count >= cfg.max_nearby_entities as usize {
                let packet = {
                    let mut all = self.spawners.lock().await;
                    let Some(s) = all.get_mut(&pos) else {
                        continue;
                    };
                    s.delay = next_delay();
                    s.packet(pos)
                };
                self.broadcast_packet_all(&packet).await;
                if spawned {
                    self.broadcast_packet_all(&CWorldEvent::new(2004, pos, 0, false))
                        .await;
                }
            }
        }
    }
}
impl Player {
    pub async fn send_spawners(&self, x: i32, z: i32) {
        let w = self.world().await;
        let packets: Vec<_> = w
            .spawners
            .lock()
            .await
            .iter()
            .filter(|(pos, _)| pos.0.x >> 4 == x && pos.0.z >> 4 == z)
            .map(|(p, s)| s.packet(*p))
            .collect();
        for packet in packets {
            self.client.send_packet_now(&packet).await;
        }
    }
}

impl World {
    /// One bounded surface attempt per category, never generate chunks for spawning.
    pub(crate) async fn natural_spawns(
        self: &Arc<Self>,
        tick: i64,
        players: &[Arc<Player>],
        entities: &[Arc<dyn crate::entity::EntityBase>],
    ) {
        use crate::entity::{
            ai::{goal::target_goal::TargetGoal, path::loaded_state},
            animals::animal_kind,
        };
        if !self
            .gamerules
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .do_mob_spawning
        {
            return;
        }
        let cfg = pumpkin_config::advanced_config();
        let perf = &cfg.performance;
        let range = perf
            .mob_spawn_range
            .min(u32::from(
                pumpkin_config::BASIC_CONFIG.simulation_distance.get(),
            ))
            .min(8) as i32
            * 16;
        if range == 0 || players.is_empty() {
            return;
        }
        for (passive, enabled, interval, limit) in [
            (
                true,
                perf.spawn_animals,
                cfg.ticks_per.animal_spawns,
                cfg.spawn_limits.animals,
            ),
            (
                false,
                perf.spawn_monsters,
                cfg.ticks_per.monster_spawns,
                cfg.spawn_limits.monsters,
            ),
        ] {
            if !enabled || interval == 0 || limit == 0 || tick % i64::from(interval) != 0 {
                continue;
            }
            if !passive
                && (self.current_difficulty() == Difficulty::Peaceful
                    || !(12542..=23459).contains(&self.level_time.lock().await.query_daytime()))
            {
                continue;
            }
            if entities
                .iter()
                .filter(|e| {
                    let n = e.get_entity().entity_type.resource_name;
                    if passive {
                        animal_kind(n)
                    } else {
                        TargetGoal::range_for(n).is_some()
                    }
                })
                .take(limit)
                .count()
                >= limit
            {
                continue;
            }
            let player = &players[rand::random::<u32>() as usize % players.len()];
            if !player.has_client_loaded() || player.gamemode.load() == GameMode::Spectator {
                continue;
            }
            let origin = player.position();
            let offset = || i32::from(rand::random::<u16>()) % (2 * range + 1) - range;
            let x = origin.x.floor() as i32 + offset();
            let z = origin.z.floor() as i32 + offset();
            if !player
                .watched_section
                .load()
                .is_within_distance(x >> 4, z >> 4)
            {
                continue;
            }
            let base = origin.y.floor() as i32;
            let mut air = 0;
            for y in ((base - 16).max(-64)..=(base + 16).min(319)).rev() {
                let Some(id) = loaded_state(self, BlockPos::new(x, y, z)).await else {
                    break;
                };
                if id == 0 {
                    air += 1;
                    continue;
                }
                if air < 2 {
                    break;
                }
                let Some(block) = pumpkin_world::block::registry::get_block_by_state_id(id) else {
                    break;
                };
                if block.name != "grass_block"
                    && (passive || !matches!(block.name, "stone" | "dirt" | "sand" | "gravel"))
                {
                    break;
                }
                let point = BlockPos::new(x, y + 1, z).0.to_f64().add_raw(0.5, 0., 0.5);
                let info = &self.level.level_info;
                let (sx, sz) = self
                    .custom_spawn
                    .load()
                    .map_or((info.spawn_x, info.spawn_z), |(pos, _)| (pos.0.x, pos.0.z));
                if (point.x - f64::from(sx)).powi(2) + (point.z - f64::from(sz)).powi(2) < 576.
                    || origin.squared_distance_to_vec(point) > 16384.
                    || players
                        .iter()
                        .any(|p| p.position().squared_distance_to_vec(point) < 576.)
                    || entities
                        .iter()
                        .any(|e| e.get_entity().pos.load().squared_distance_to_vec(point) < 2.)
                {
                    break;
                }
                let types = if passive {
                    ["cow", "pig", "sheep", "chicken"]
                } else {
                    ["zombie", "skeleton", "creeper", "zombie"]
                };
                if let Some(kind) =
                    EntityType::from_name(types[usize::from(rand::random::<u8>() % 4)])
                {
                    self.spawn_entity(mob::from_type(kind, point, self).await)
                        .await;
                }
                break;
            }
        }
    }
}

pub(crate) fn mob_kind(name: &str) -> Option<EntityType> {
    EntityType::from_name(name).filter(|e| {
        e.max_health.is_some() && !matches!(e.resource_name, "player" | "armor_stand" | "phantom")
    })
}
pub(crate) fn placed_kind(stack: &pumpkin_world::item::ItemStack) -> Option<EntityType> {
    if stack.item.id != pumpkin_data::item::Item::SPAWNER.id {
        return None;
    }
    let (_, data) = stack.patch.added.iter().find(|(id, _)| *id == 6)?;
    let [8, hi, lo, text @ ..] = data.as_slice() else {
        return None;
    };
    if text.len() != usize::from(u16::from_be_bytes([*hi, *lo])) {
        return None;
    }
    mob_kind(std::str::from_utf8(text).ok()?.strip_suffix(" Spawner")?)
}
