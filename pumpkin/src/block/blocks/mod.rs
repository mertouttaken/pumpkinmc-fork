use pumpkin_data::block::Block;
use pumpkin_data::screen::WindowType;
use pumpkin_inventory::{Container, OpenContainer};
use pumpkin_util::math::position::BlockPos;

use crate::{entity::player::Player, server::Server};

pub(crate) mod chest;
pub(crate) mod crafting_table;
pub(crate) mod crops;
pub(crate) mod dirt_path;
pub(crate) mod doors;
pub(crate) mod falling;
pub(crate) mod farmland;
pub(crate) mod fence_gates;
pub(crate) mod fences;
pub(crate) mod fire;
pub(crate) mod fluids;
pub(crate) mod frosted_ice;
pub(crate) mod furnace;
pub(crate) mod jukebox;
pub(crate) mod logs;
pub(crate) mod redstone;
pub(crate) mod sugar_cane;
pub(crate) mod tnt;
pub(crate) mod torches;
/// The standard open container creates a new container if a container of the same block
/// type does not exist at the selected block location. If a container of the same type exists, the player
/// is added to the currently connected players to that container.
pub async fn standard_open_container<C: Container + Default + 'static>(
    block: &Block,
    player: &Player,
    location: BlockPos,
    server: &Server,
    window_type: WindowType,
) {
    let entity_id = player.entity_id();
    let world = player.world().await;
    // Search and insert under the same lock so two viewers share one inventory,
    // rechecking the live block to avoid leaking a ghost container if broken concurrently.
    {
        let menu_world = player.world().await;
        let mut containers = menu_world.open_containers.write().await;
        if !world
            .get_block(&location)
            .await
            .is_ok_and(|b| b.id == block.id)
        {
            return;
        }
        let id = if let Some((id, _)) = containers.by_pos_block(location, block.id) {
            if let Some(container) = containers.get_mut(&id) {
                container.add_player(entity_id);
            }
            id
        } else {
            let id = u64::from(server.new_container_id());
            let container = OpenContainer::new_empty_container::<C>(
                entity_id,
                Some(location),
                Some(block.clone()),
            );
            containers.insert(id, container);
            id
        };
        player.open_container.store(Some(id));
    }
    player.open_container(server, window_type).await;
}

pub async fn standard_open_container_unique<C: Container + Default + 'static>(
    block: &Block,
    player: &Player,
    location: BlockPos,
    server: &Server,
    window_type: WindowType,
) {
    {
        let entity_id = player.entity_id();
        let menu_world = player.world().await;
        let mut open_containers = menu_world.open_containers.write().await;
        let mut id_to_use = -1;

        // TODO: we can do better than brute force
        for (id, container) in open_containers.iter() {
            if let Some(a_block) = container.get_block() {
                if a_block.id == block.id && container.all_player_ids().is_empty() {
                    id_to_use = *id as i64;
                }
            }
        }

        if id_to_use == -1 {
            let new_id = server.new_container_id();
            log::debug!("Creating new unique container id: {new_id}");
            let open_container = OpenContainer::new_empty_container::<C>(
                entity_id,
                Some(location),
                Some(block.clone()),
            );

            open_containers.insert(new_id.into(), open_container);

            player.open_container.store(Some(new_id.into()));
        } else {
            log::debug!("Using previous unique container id: {id_to_use}");
            if let Some(unique_container) = open_containers
                .relocate(id_to_use as u64, Some(location))
                .await
            {
                unique_container.add_player(entity_id);
                player
                    .open_container
                    .store(Some(id_to_use.try_into().unwrap()));
            }
        }
    }
    player.open_container(server, window_type).await;
}

/// Each workstation has a private menu. Close each viewer outside the map lock
/// so the normal close path returns inputs and discards only the preview.
pub async fn close_workstations(
    block: &Block,
    breaker: &Player,
    location: BlockPos,
    server: &Server,
) {
    let world = breaker.world().await;
    let ids = world
        .get_all_container_ids(location, block.clone())
        .await
        .unwrap_or_default();
    for id in ids.into_iter().map(u64::from) {
        let viewers = world
            .open_containers
            .read()
            .await
            .get(&id)
            .map(OpenContainer::all_player_ids)
            .unwrap_or_default();
        for entity in viewers {
            if let Some(viewer) = world.get_player_by_id(entity).await
                && viewer.open_container.load() == Some(id)
            {
                viewer.close_container().await;
                viewer.finish_menu(server).await;
                viewer.send_inventory().await;
            }
        }
    }
}
