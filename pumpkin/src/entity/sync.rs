use super::{Entity, EntityBase, ai::path::NavigatorGoal, mob::MobEntity, player::Player};
use crate::server::Server;
use bytes::Bytes;
use pumpkin_data::{entity::EntityType, item::Item};
use pumpkin_protocol::{ClientPacket, client::play::tracking::*, codec::var_int::VarInt};
use pumpkin_util::{GameMode, math::vector3::Vector3};
use pumpkin_world::item::ItemStack;
use std::sync::{Arc, atomic::Ordering::Relaxed};
use uuid::Uuid;

pub(super) fn coords(v: Vector3<f64>) -> [f64; 3] {
    [v.x, v.y, v.z]
}
fn frame(packet: &impl ClientPacket) -> Bytes {
    let mut buf = Vec::new();
    packet
        .write(&mut buf)
        .expect("writing fixed entity packet into Vec");
    buf.into()
}
impl Entity {
    pub(super) async fn spawn_frames(
        &self,
        living: Option<&super::living::LivingEntity>,
    ) -> Vec<Bytes> {
        let id = self.entity_id.into();
        let mut frames = vec![
            frame(&self.create_spawn_packet()),
            frame(&CPositionSync {
                id,
                position: coords(self.pos.load()),
                motion: coords(self.velocity.load()),
                yaw: self.yaw.load(),
                pitch: self.pitch.load(),
                ground: self.on_ground.load(Relaxed),
            }),
        ];
        if let Some(living) = living
            && !super::riding::vehicle(self.entity_type.resource_name)
            && self.entity_type.max_health.is_some()
        {
            let health = living.max_health();
            let props = [(VarInt(18), f64::from(health), VarInt(0))];
            frames.push(frame(&CAttributes {
                id,
                count: VarInt(1),
                properties: &props,
            }));
        }
        if self.entity_type == EntityType::SMALL_FIREBALL {
            // Shot::tick keeps the fireball's velocity constant.
            frames.push(frame(&CProjectilePower {
                id,
                acceleration: 0.,
            }));
        }
        if self.has_leash.load(std::sync::atomic::Ordering::Relaxed)
            && let Some((holder, _)) = *self.leash.lock().await
        {
            frames.push(frame(&CEntityLink {
                id: self.entity_id,
                holder,
            }));
        }
        frames
    }
    pub(crate) async fn release_leash(&self, expected: Option<i32>) {
        if !self.has_leash.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let paid = {
            let mut link = self.leash.lock().await;
            let Some((holder, paid)) = *link else {
                self.has_leash
                    .store(false, std::sync::atomic::Ordering::Relaxed);
                return;
            };
            if expected.is_some_and(|id| id != holder) {
                return;
            }
            *link = None;
            self.has_leash
                .store(false, std::sync::atomic::Ordering::Relaxed);
            paid
        };
        let world = self.world.read().await.clone();
        self.tracked(
            &world,
            &CEntityLink {
                id: self.entity_id,
                holder: 0,
            },
        )
        .await;
        if paid {
            crate::block::drop_stack(
                &world,
                &self.block_pos.load(),
                ItemStack::new(1, Item::LEAD),
            )
            .await;
        }
    }
}

impl MobEntity {
    pub(super) async fn follow_leash(&self) {
        let e = &self.living_entity.entity;
        if !e.has_leash.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let link = *e.leash.lock().await;
        let Some((holder, _)) = link else {
            return;
        };
        let world = e.world.read().await.clone();
        if let Some(p) = world.get_player_by_id(holder).await
            && p.living_entity.health.load() > 0.
            && p.gamemode.load() != GameMode::Spectator
        {
            let here = e.pos.load();
            let to = p.living_entity.entity.pos.load();
            let distance = here.squared_distance_to_vec(to);
            if distance <= 100. {
                if distance > 9. {
                    self.navigator.lock().await.set_progress(NavigatorGoal {
                        current_progress: here,
                        destination: to,
                        speed: 0.25,
                    });
                }
                return;
            }
        }
        e.release_leash(Some(holder)).await;
    }
}
impl Player {
    pub(super) async fn interact_leash(&self, e: &Entity, held: Option<(usize, ItemStack)>) {
        let mut link = e.leash.lock().await;
        if link.is_some() {
            drop(link);
            e.release_leash(Some(self.entity_id())).await;
            return;
        }
        let Some((slot, s)) = held else {
            return;
        };
        if s.item.id != Item::LEAD.id || !self.consume_one(slot, &s, None).await {
            return;
        }
        *link = Some((self.entity_id(), self.gamemode.load() != GameMode::Creative));
        e.has_leash
            .store(true, std::sync::atomic::Ordering::Relaxed);
        drop(link);
        e.tracked(
            &*self.world().await,
            &CEntityLink {
                id: e.entity_id,
                holder: self.entity_id(),
            },
        )
        .await;
    }
    pub(crate) async fn sync_player_attributes(&self) {
        // Java 769 registry keys in assets/attributes.json.
        let props = [
            (VarInt(6), self.block_interaction_range(), VarInt(0)),
            (VarInt(18), f64::from(self.max_health()), VarInt(0)),
        ];
        self.client
            .enqueue_packet(&CAttributes {
                id: self.entity_id().into(),
                count: props.len().into(),
                properties: &props,
            })
            .await;
    }
    pub(super) async fn enter_combat(&self) {
        let now = self.tick_counter.load(Relaxed);
        let mut state = self.combat_time.lock().await;
        if let Some((_, last)) = state.as_mut() {
            *last = now;
            return;
        }
        *state = Some((now, now));
        drop(state);
        self.client.enqueue_packet(&CCombatEnter).await;
    }
    pub(super) async fn finish_combat(&self, force: bool) {
        let mut state = self.combat_time.lock().await;
        let Some((start, last)) = *state else {
            return;
        };
        let now = self.tick_counter.load(Relaxed);
        if !force && now.wrapping_sub(last) < 300 {
            return;
        }
        *state = None;
        drop(state);
        self.client
            .enqueue_packet(&CCombatEnd {
                duration: VarInt(now.wrapping_sub(start).max(0)),
            })
            .await;
    }
    pub(crate) async fn reset_camera(&self, correct: bool) {
        if self.camera.swap(None).is_none() {
            return;
        }
        self.client
            .enqueue_packet(&CCamera {
                id: self.entity_id().into(),
            })
            .await;
        let e = &self.living_entity.entity;
        if correct && self.awaiting_teleport.lock().await.is_none() {
            self.force_tp(e.pos.load()).await;
            self.client
                .enqueue_packet(&CPlayerRotation {
                    yaw: e.yaw.load(),
                    pitch: e.pitch.load(),
                })
                .await;
        }
    }
    pub(crate) async fn attach_camera(self: &Arc<Self>, id: i32) {
        if self.gamemode.load() != GameMode::Spectator
            || self.awaiting_teleport.lock().await.is_some()
        {
            return;
        }
        if id == self.entity_id() {
            self.reset_camera(true).await;
            return;
        }
        let world = self.world().await;
        let target: Arc<dyn EntityBase> = if let Some(p) = world.get_player_by_id(id).await {
            if p.gamemode.load() == GameMode::Spectator {
                return;
            }
            p
        } else if let Some(t) = world.get_entity_by_id(id).await {
            if !t.get_entity().tracked_by(self) {
                return;
            }
            t
        } else {
            return;
        };
        let e = target.get_entity();
        let eye = self.living_entity.entity.pos.load().add_raw(
            0.,
            f64::from(self.living_entity.entity.standing_eye_height),
            0.,
        );
        if e.bounding_box.load().squared_magnitude(eye) > 36.
            || target
                .get_living_entity()
                .is_some_and(|l| l.health.load() <= 0.)
        {
            return;
        }
        self.dismount().await;
        self.camera.store(Some((e.entity_uuid, id)));
        self.client
            .enqueue_packet(&CLookAt {
                anchor: VarInt(1),
                target: coords(
                    e.pos
                        .load()
                        .add_raw(0., f64::from(e.standing_eye_height), 0.),
                ),
                entity: Some((id.into(), VarInt(1))),
            })
            .await;
        self.client.enqueue_packet(&CCamera { id: id.into() }).await;
    }
    pub(crate) async fn follow_camera(self: &Arc<Self>) {
        let Some((uuid, id)) = self.camera.load() else {
            return;
        };
        if self.client.resyncing() {
            return;
        }
        let world = self.world().await;
        let target: Option<Arc<dyn EntityBase>> =
            if let Some(p) = world.get_player_by_uuid(uuid).await {
                if p.gamemode.load() == GameMode::Spectator || p.client.closed.load(Relaxed) {
                    None
                } else {
                    Some(p)
                }
            } else {
                world.entities.read().await.get(&uuid).cloned()
            };
        if let Some(t) = target
            && t.get_entity().entity_id == id
            && self.gamemode.load() == GameMode::Spectator
            && !t.get_living_entity().is_some_and(|l| l.health.load() <= 0.)
        {
            let e = t.get_entity();
            let own = &self.living_entity.entity;
            if self.camera.load() != Some((uuid, id)) {
                return;
            }
            let old = own.chunk_pos.load();
            own.set_pos(e.pos.load());
            own.set_rotation(e.yaw.load(), e.pitch.load());
            if old != own.chunk_pos.load() {
                crate::world::chunker::update_position(self).await;
            }
        } else {
            self.reset_camera(true).await;
        }
    }
    pub(super) async fn spectator_teleport(self: &Arc<Self>, server: &Server, uuid: Uuid) {
        if !self.has_client_loaded()
            || self.gamemode.load() != GameMode::Spectator
            || self.awaiting_teleport.lock().await.is_some()
        {
            return;
        }
        let current = self.world().await;
        let worlds = server.worlds.read().await.clone();
        for world in worlds {
            let target: Arc<dyn EntityBase> = if let Some(p) = world.get_player_by_uuid(uuid).await
            {
                p
            } else if let Some(t) = world.entities.read().await.get(&uuid).cloned() {
                t
            } else {
                continue;
            };
            let e = target.get_entity();
            if e.entity_id == self.entity_id()
                || target
                    .get_living_entity()
                    .is_some_and(|l| l.health.load() <= 0.)
            {
                return;
            }
            self.reset_camera(false).await;
            self.dismount().await;
            let (pos, yaw, pitch) = (e.pos.load(), e.yaw.load(), e.pitch.load());
            if Arc::ptr_eq(&current, &world) {
                self.request_teleport(pos, yaw, pitch).await;
                crate::world::chunker::update_position(self).await;
            } else {
                self.teleport_world(world, Some(pos), Some(yaw), Some(pitch))
                    .await;
            }
            return;
        }
    }
}
