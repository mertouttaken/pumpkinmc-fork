use std::{num::NonZeroU8, sync::Arc};

use pumpkin_config::BASIC_CONFIG;
use pumpkin_protocol::client::play::{CCenterChunk, CUnloadChunk};
use pumpkin_util::math::vector2::Vector2;
use pumpkin_world::cylindrical_chunk_iterator::Cylindrical;

use crate::entity::player::Player;

pub async fn get_view_distance(player: &Player) -> NonZeroU8 {
    player.config.lock().await.view_distance.clamp(
        unsafe { NonZeroU8::new_unchecked(2) },
        BASIC_CONFIG.view_distance,
    )
}

pub async fn player_join(player: &Arc<Player>, initial: Option<Vector2<i32>>) {
    let chunk_pos = player.living_entity.entity.chunk_pos.load();

    log::debug!("Sending center chunk to {}", player.gameprofile.name);
    player
        .client
        .send_packet_now(&CCenterChunk {
            chunk_x: chunk_pos.x.into(),
            chunk_z: chunk_pos.z.into(),
        })
        .await;
    let view_distance = get_view_distance(player).await;
    use pumpkin_protocol::client::play::{
        CChangeDifficulty, CChunkRadius, CSimulationDistance, CSpawnPosition,
    };
    player
        .client
        .send_packet_now(&CChunkRadius {
            distance: view_distance.get().into(),
        })
        .await;
    player
        .client
        .send_packet_now(&CSimulationDistance {
            distance: BASIC_CONFIG.simulation_distance.get().into(),
        })
        .await;
    let world = player.world().await;
    player
        .client
        .send_packet_now(&CChangeDifficulty::new(
            world.difficulty.load(std::sync::atomic::Ordering::Relaxed),
            world
                .difficulty_locked
                .load(std::sync::atomic::Ordering::Relaxed),
        ))
        .await;
    let spawn = world.world_spawn_position().await;
    player
        .client
        .send_packet_now(&CSpawnPosition {
            location: pumpkin_util::math::position::BlockPos::floored(spawn.x, spawn.y, spawn.z),
            angle: world.spawn_yaw(),
        })
        .await;
    log::debug!(
        "Player {} ({}) joined with view distance: {}",
        player.gameprofile.name,
        player.client.id,
        view_distance
    );

    update_view(player, initial).await;
}

pub async fn update_position(player: &Arc<Player>) {
    update_view(player, None).await;
}
async fn update_view(player: &Arc<Player>, initial: Option<Vector2<i32>>) {
    let entity = &player.living_entity.entity;

    let view_distance = get_view_distance(player).await;
    let new_chunk_center = entity.chunk_pos.load();

    let old_cylindrical = player.watched_section.load();
    let new_cylindrical = Cylindrical::new(new_chunk_center, view_distance);

    if old_cylindrical.view_distance != view_distance {
        player
            .client
            .send_packet_now(&pumpkin_protocol::client::play::CChunkRadius {
                distance: view_distance.get().into(),
            })
            .await;
    }
    if old_cylindrical != new_cylindrical {
        player
            .client
            .send_packet_now(&CCenterChunk {
                chunk_x: new_chunk_center.x.into(),
                chunk_z: new_chunk_center.z.into(),
            })
            .await;

        let mut loading_chunks = Vec::new();
        let mut unloading_chunks = Vec::new();
        Cylindrical::for_each_changed_chunk(
            old_cylindrical,
            new_cylindrical,
            |chunk_pos| {
                loading_chunks.push(chunk_pos);
            },
            |chunk_pos| {
                unloading_chunks.push(chunk_pos);
            },
        );

        // Clone Arc<World> and immediately drop the entity.world read lock to avoid
        // self-deadlock if a concurrent teleport_world acquires entity.world.write().
        let world = entity.world.read().await.clone();
        let level = &world.level;
        if !loading_chunks.is_empty() {
            level.mark_chunks_as_newly_watched(&loading_chunks).await;
        }
        let chunks_to_clean = if unloading_chunks.is_empty() {
            Vec::new()
        } else {
            level.mark_chunks_as_not_watched(&unloading_chunks).await
        };

        {
            // After marking the chunks as watched, remove chunks that we are already in the process
            // of sending.
            let mut chunk_manager = player.chunk_manager.lock().await;
            player.watched_section.store(new_cylindrical);
            chunk_manager.retain_visible(&new_cylindrical);
            loading_chunks.retain(|pos| !chunk_manager.is_chunk_pending(pos));
        };

        if !chunks_to_clean.is_empty() {
            level.clean_chunks(&chunks_to_clean).await;
            world.invalidate_chunk_caches(&chunks_to_clean);
        }
        for chunk in unloading_chunks {
            player
                .client
                .enqueue_packet(&CUnloadChunk::new(chunk.x, chunk.z))
                .await;
        }

        // The initial chunk still participates in watch/unwatch accounting.
        if let Some(key) = initial
            && loading_chunks.contains(&key)
        {
            loading_chunks.retain(|p| *p != key);
            let loaded = world.level.try_get_chunk(key).map(|v| v.value().clone());
            if let Some(chunk) = loaded {
                if !chunk.read().await.generation.markers.is_empty() {
                    world.queue_structures(key);
                }
            }
            player.send_signs(key.x, key.z).await;
            player.send_spawners(key.x, key.z).await;
        }
        if !loading_chunks.is_empty() {
            world.spawn_world_chunks(player.clone(), loading_chunks, new_chunk_center);
        }
    }
}
