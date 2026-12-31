use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
};

use async_trait::async_trait;
use pumpkin_data::{
    block::Block,
    damage::DamageType,
    item::Item,
    sound::{Sound, SoundCategory},
};
use pumpkin_util::math::{position::BlockPos, vector3::Vector3};
use pumpkin_world::{block::BlockDirection, item::ItemStack};

use crate::{
    block::blocks::falling::can_fall_through,
    server::Server,
    world::{BlockFlags, World},
};

use super::{Entity, EntityBase, living::LivingEntity};

pub struct FallingBlockEntity {
    entity: Entity,
    block_state_id: u16,
    block_name: &'static str,
    start_y: f64,
    age: AtomicU32,
    done: AtomicBool,
}

impl FallingBlockEntity {
    #[must_use]
    pub fn new(entity: Entity, block_state_id: u16, block_name: &'static str) -> Self {
        let start_y = entity.pos.load().y;
        entity.spawn_data.store(i32::from(block_state_id), Relaxed);
        Self {
            entity,
            block_state_id,
            block_name,
            start_y,
            age: AtomicU32::new(0),
            done: AtomicBool::new(false),
        }
    }

    async fn resolve_concrete_state(&self, world: &World, pos: BlockPos) -> u16 {
        let Some(prefix) = self.block_name.strip_suffix("_concrete_powder") else {
            return self.block_state_id;
        };
        let mut touches_water = world
            .get_block(&pos)
            .await
            .is_ok_and(|b| b.id == Block::WATER.id);
        if !touches_water {
            for dir in BlockDirection::horizontal() {
                if world
                    .get_block(&pos.offset(dir.to_offset()))
                    .await
                    .is_ok_and(|b| b.id == Block::WATER.id)
                {
                    touches_water = true;
                    break;
                }
            }
        }
        if touches_water {
            let hardened_name = format!("{prefix}_concrete");
            if let Some(concrete) = Block::from_registry_key(&hardened_name) {
                return concrete.default_state_id;
            }
        }
        self.block_state_id
    }

    async fn drop_as_item(&self, world: &Arc<World>, pos: BlockPos) {
        let do_tile_drops = world
            .gamerules
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .do_tile_drops;
        if !do_tile_drops {
            return;
        }
        if let Some(item) = Item::from_registry_key(self.block_name) {
            crate::block::drop_stack(world, &pos, ItemStack::new(1, item)).await;
        }
    }

    async fn apply_anvil_landing(&self, world: &Arc<World>, land_pos: BlockPos) {
        let kind = match self.block_name {
            "pointed_dripstone" => DamageType::FALLING_STALACTITE,
            "anvil" | "chipped_anvil" | "damaged_anvil" => {
                world
                    .play_block_sound(Sound::BlockAnvilLand, SoundCategory::Blocks, land_pos)
                    .await;
                if !pumpkin_config::advanced_config()
                    .world_physics
                    .anvil_fall_damage
                {
                    return;
                }
                DamageType::FALLING_ANVIL
            }
            _ => return,
        };
        let fall_dist = (self.start_y - f64::from(land_pos.0.y)).max(0.0);
        if fall_dist <= 1.0 {
            return;
        }
        let damage = (((fall_dist - 1.0) * 2.0).floor() as f32).min(40.0);
        if damage <= 0.0 {
            return;
        }
        let center = land_pos.to_f64();
        let players: Vec<_> = {
            let map = world.players.read().await;
            map.values()
                .filter(|player| {
                    let p = player.position();
                    (p.x - center.x).abs() <= 0.85
                        && (p.z - center.z).abs() <= 0.85
                        && (p.y - center.y).abs() <= 1.2
                })
                .cloned()
                .collect()
        };
        for player in players {
            player.damage(damage, kind).await;
        }
        let entities: Vec<_> = {
            let map = world.entities.read().await;
            map.values()
                .filter(|entity| {
                    let e = entity.get_entity();
                    if e.entity_id == self.entity.entity_id || entity.get_living_entity().is_none()
                    {
                        return false;
                    }
                    let p = e.pos.load();
                    (p.x - center.x).abs() <= 0.85
                        && (p.z - center.z).abs() <= 0.85
                        && (p.y - center.y).abs() <= 1.2
                })
                .cloned()
                .collect()
        };
        for entity in entities {
            entity.damage(damage, kind).await;
        }
    }
}

#[async_trait]
impl EntityBase for FallingBlockEntity {
    async fn tick(&self, _server: &Server) {
        if self.done.load(Relaxed) {
            return;
        }
        let world = self.entity.world.read().await.clone();
        let age = self.age.fetch_add(1, Relaxed);
        let pos = self.entity.pos.load();

        if age > 600 || pos.y < -64.0 {
            self.done.store(true, Relaxed);
            self.entity.remove().await;
            if pos.y >= -64.0 {
                self.drop_as_item(&world, self.entity.block_pos.load())
                    .await;
            }
            return;
        }

        let mut vel = self.entity.velocity.load();
        vel.y = (vel.y - 0.04) * 0.98;
        let next_y = pos.y + vel.y;
        let bx = pos.x.floor() as i32;
        let bz = pos.z.floor() as i32;
        // Inspect the swept column: terminal velocity can cross two blocks per tick.
        let mut landing = None;
        for y in ((next_y.floor() as i32).max(-64)..=pos.y.floor() as i32).rev() {
            let at = BlockPos::new(bx, y, bz);
            let Ok((block, state)) = world.get_block_and_block_state(&at).await else {
                return;
            };
            if self.block_name.ends_with("_concrete_powder") && block.id == Block::WATER.id {
                landing = Some(at);
                break;
            }
            if !can_fall_through(&block, &state) {
                landing = Some(at.up());
                break;
            }
        }
        if let Some(land_pos) = landing {
            self.done.store(true, Relaxed);
            if self.block_name == "pointed_dripstone" {
                self.apply_anvil_landing(&world, land_pos).await;
                self.drop_as_item(&world, land_pos).await;
            } else if let Ok((block, state)) = world.get_block_and_block_state(&land_pos).await
                && can_fall_through(&block, &state)
                && world
                    .replace_block_state(
                        &land_pos,
                        state.id,
                        self.resolve_concrete_state(&world, land_pos).await,
                        BlockFlags::NOTIFY_ALL,
                    )
                    .await
            {
                self.apply_anvil_landing(&world, land_pos).await;
            } else {
                self.drop_as_item(&world, land_pos).await;
            }
            self.entity.remove().await;
        } else {
            let next_pos = Vector3::new(pos.x, next_y, pos.z);
            self.entity.set_velocity(vel).await;
            self.entity.teleport(next_pos, 0.0, 0.0).await;
        }
    }

    fn get_entity(&self) -> &Entity {
        &self.entity
    }

    fn get_living_entity(&self) -> Option<&LivingEntity> {
        None
    }
}
