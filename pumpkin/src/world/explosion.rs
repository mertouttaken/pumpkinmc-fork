use std::collections::HashSet;
use std::sync::Arc;

use pumpkin_util::math::{position::BlockPos, vector3::Vector3};

use crate::{
    block::{DropContext, drop_with_context, fixtures::contains_water},
    server::Server,
};

use super::{BlockFlags, World};
use crate::entity::{
    EntityBase,
    ai::goal::target_goal::{scaled_damage, visible},
};
use pumpkin_data::{damage::DamageType, entity::EntityType};
use pumpkin_util::GameMode;

async fn rail_at(world: &World, pos: BlockPos) -> bool {
    crate::entity::ai::path::loaded_state(world, pos)
        .await
        .and_then(pumpkin_data::block::Block::from_state_id)
        .is_some_and(|b| b.name.ends_with("rail"))
}

pub struct Explosion {
    power: f32,
    pos: Vector3<f64>,
    pub(super) protect_rails: bool,
}
impl Explosion {
    #[must_use]
    pub fn new(power: f32, pos: Vector3<f64>) -> Self {
        Self {
            power,
            pos,
            protect_rails: false,
        }
    }
    pub(super) async fn damage_entities(
        &self,
        world: &Arc<World>,
        mob_source: bool,
        mut charged: bool,
    ) {
        let radius = f64::from(self.power) * 2.0;
        // Never retain world collection guards across damage callbacks.
        let targets: Vec<_> = world
            .entities
            .read()
            .await
            .values()
            .filter(|target| {
                let entity = target.get_entity();
                entity.entity_type != EntityType::PLAYER
                    && (target.get_living_entity().is_some() || target.dropped_item().is_some())
                    && entity.pos.load().squared_distance_to_vec(self.pos) <= radius * radius
            })
            .cloned()
            .collect();
        let players = world.nearby_player_list(self.pos, radius).await;
        for player in players {
            if player.has_client_loaded()
                && matches!(
                    player.gamemode.load(),
                    GameMode::Survival | GameMode::Adventure
                )
            {
                self.hit(world, player.as_ref(), radius, mob_source).await;
            }
        }
        for target in targets {
            let alive = target
                .get_living_entity()
                .is_some_and(|l| l.health.load() > 0.);
            self.hit(world, target.as_ref(), radius, false).await;
            if charged
                && alive
                && target
                    .get_living_entity()
                    .is_some_and(|l| l.health.load() <= 0.)
                && world
                    .gamerules
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .do_mob_loot
            {
                use pumpkin_data::item::Item;
                let e = target.get_entity();
                let head = match e.entity_type.resource_name {
                    "creeper" => Item::CREEPER_HEAD,
                    "skeleton" | "stray" | "bogged" => Item::SKELETON_SKULL,
                    "zombie" | "husk" | "drowned" => Item::ZOMBIE_HEAD,
                    "piglin" => Item::PIGLIN_HEAD,
                    "wither_skeleton" => Item::WITHER_SKELETON_SKULL,
                    _ => continue,
                };
                charged = false;
                crate::block::drop_stack(
                    world,
                    &e.block_pos.load(),
                    pumpkin_world::item::ItemStack::new(1, head),
                )
                .await;
            }
        }
    }

    async fn hit(&self, world: &World, target: &dyn EntityBase, radius: f64, scale: bool) {
        let entity = target.get_entity();
        if entity.is_invulnerable_to(&DamageType::EXPLOSION)
            || target
                .get_living_entity()
                .is_some_and(|living| living.health.load() <= 0.)
        {
            return;
        }
        let distance = entity.pos.load().squared_distance_to_vec(self.pos).sqrt();
        if distance > radius {
            return;
        }
        let bounds = entity.bounding_box.load();
        let size = bounds.max.sub(&bounds.min);
        // Sample across the target volume so partial cover reduces the impact.
        let mut rays = 0;
        let mut clear = 0;
        let steps = |length: f64| (length * 2.0 + 1.0).floor().clamp(1., 8.) as usize;
        let (nx, ny, nz) = (steps(size.x), steps(size.y), steps(size.z));
        for x in 0..=nx {
            for y in 0..=ny {
                for z in 0..=nz {
                    let point = bounds.min.add_raw(
                        size.x * x as f64 / nx as f64,
                        size.y * y as f64 / ny as f64,
                        size.z * z as f64 / nz as f64,
                    );
                    rays += 1;
                    if visible(world, point, self.pos.add_raw(0., 0.0625, 0.)).await {
                        clear += 1;
                    }
                }
            }
        }
        let impact = (1.0 - distance / radius) * f64::from(clear) / f64::from(rays);
        if impact <= 0.0 {
            return;
        }
        let damage = ((impact * impact + impact) * 3.5 * radius + 1.).floor() as f32;
        let amount = if scale {
            scaled_damage(damage, &world.current_difficulty())
        } else {
            damage
        };
        if amount <= 0. {
            return;
        }
        let delta = bounds
            .min
            .add_raw(size.x * 0.5, size.y * 0.85, size.z * 0.5)
            .sub(&self.pos);
        // Hurt cooldown can reject damage after a direct projectile hit.
        // The blast still imparts its own impulse.
        if let Some(item) = target.dropped_item() {
            if item.blast(amount).await {
                return;
            }
        } else if let Some(player) = world.get_player_by_id(entity.entity_id).await {
            player
                .take_hit(amount, DamageType::EXPLOSION, false, Some(self.pos))
                .await;
        } else {
            target.damage(amount, DamageType::EXPLOSION).await;
        }
        let kb_mult = pumpkin_config::advanced_config()
            .combat
            .explosion_knockback_multiplier;
        if kb_mult > 0.0 && delta.length_squared() > 1e-10 {
            let scaled = impact * kb_mult;
            let impulse = delta.normalize().multiply(scaled, scaled, scaled);
            entity
                .set_velocity(entity.velocity.load().add(&impulse))
                .await;
        }
    }

    async fn get_blocks_to_destroy(&self, world: &World) -> Vec<BlockPos> {
        let mut set = HashSet::new();
        let mut protected = HashSet::new();
        let mut cell_resistance: std::collections::HashMap<BlockPos, Option<f32>> =
            std::collections::HashMap::new();
        let mut state_resistance: std::collections::HashMap<u16, f32> =
            std::collections::HashMap::new();
        for x in 0..16 {
            for y in 0..16 {
                'block2: for z in 0..16 {
                    if x != 0 && x != 15 && z != 0 && z != 15 && y != 0 && y != 15 {
                        continue;
                    }

                    let mut x = f64::from(x) / 15.0 * 2.0 - 1.0;
                    let mut y = f64::from(y) / 15.0 * 2.0 - 1.0;
                    let mut z = f64::from(z) / 15.0 * 2.0 - 1.0;

                    let sqrt = (x * x + y * y + z * z).sqrt();
                    x /= sqrt;
                    y /= sqrt;
                    z /= sqrt;

                    let mut pos_x = self.pos.x;
                    let mut pos_y = self.pos.y + 0.0625;
                    let mut pos_z = self.pos.z;

                    let mut h = self.power * (0.7 + rand::random::<f32>() * 0.6);
                    let mut last_pos = None;
                    let mut last_resistance = 0.0f32;
                    while h > 0.0 {
                        let block_pos = BlockPos::floored(pos_x, pos_y, pos_z);
                        let resistance = if last_pos == Some(block_pos) {
                            last_resistance
                        } else {
                            let cached = if let Some(&val) = cell_resistance.get(&block_pos) {
                                val
                            } else {
                                let state =
                                    crate::entity::ai::path::loaded_state(world, block_pos).await;
                                let loaded = state.map(|state_id| {
                                    let res =
                                        *state_resistance.entry(state_id).or_insert_with(|| {
                                            let Some(block) =
                                                pumpkin_data::block::Block::from_state_id(state_id)
                                            else {
                                                return 0.0;
                                            };
                                            if contains_water(&block, state_id) {
                                                block.blast_resistance.max(
                                                    pumpkin_data::block::Block::WATER
                                                        .blast_resistance,
                                                )
                                            } else {
                                                block.blast_resistance
                                            }
                                        });
                                    res
                                });
                                // A primed cart blast passes through rails and their supports.
                                let loaded = if self.protect_rails
                                    && loaded.is_some()
                                    && (state
                                        .and_then(pumpkin_data::block::Block::from_state_id)
                                        .is_some_and(|b| b.name.ends_with("rail"))
                                        || rail_at(world, block_pos.up()).await)
                                {
                                    protected.insert(block_pos);
                                    Some(0.)
                                } else {
                                    loaded
                                };
                                cell_resistance.insert(block_pos, loaded);
                                loaded
                            };
                            let Some(res) = cached else {
                                continue 'block2;
                            };
                            last_pos = Some(block_pos);
                            last_resistance = res;
                            res
                        };

                        if resistance > 0.0 {
                            h -= (resistance + 0.3) * 0.3;
                        }
                        if h > 0.0 {
                            set.insert(block_pos);
                        }
                        pos_x += x * 0.3;
                        pos_y += y * 0.3;
                        pos_z += z * 0.3;
                        h -= 0.225_000_01f32;
                    }
                }
            }
        }

        set.into_iter().filter(|p| !protected.contains(p)).collect()
    }

    pub async fn explode(
        &self,
        server: &Server,
        world: &Arc<World>,
        mob_source: bool,
        block_source: bool,
    ) {
        let blocks = self.get_blocks_to_destroy(world).await;
        let (drops, decay) = {
            let rules = world.gamerules.read().unwrap_or_else(|e| e.into_inner());
            (
                rules.do_tile_drops,
                if block_source {
                    rules.block_explosion_drop_decay
                } else if mob_source {
                    rules.mob_explosion_drop_decay
                } else {
                    rules.tnt_explosion_drop_decay
                },
            )
        };
        // TODO: fire
        for pos in blocks {
            let Ok((block, block_state)) = world.get_block_and_block_state(&pos).await else {
                continue;
            };

            if block_state.air {
                continue;
            }

            let pumpkin_block = server.block_registry.get_pumpkin_block(&block);

            let replacement = if contains_water(&block, block_state.id) {
                pumpkin_data::block::Block::WATER.default_state_id
            } else {
                pumpkin_data::block::Block::AIR.default_state_id
            };
            let mut context = DropContext {
                explosion_radius: decay.then_some(self.power),
                ..Default::default()
            };
            let (_, changed, paired) = world
                .write_block_state(
                    &pos,
                    replacement,
                    BlockFlags::NOTIFY_ALL,
                    Some(block_state.id),
                    None,
                    Some(&mut context),
                )
                .await;
            if !changed {
                continue;
            }

            if drops && pumpkin_block.is_none_or(|s| s.should_drop_items_on_explosion()) {
                context.matching_half = Some(paired);
                drop_with_context(world, &block, &pos, false, block_state.id, context).await;
            }
            if let Some(pumpkin_block) = pumpkin_block {
                pumpkin_block.explode(&block, world, pos).await;
            }
        }
    }
}
