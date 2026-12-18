use crate::entity::{Entity, experience_orb::ExperienceOrbEntity, item::ItemEntity};
use pumpkin_data::{entity::EntityType, item::Item};
use rand::Rng;
use std::sync::Arc;

// Base Java 1.21.4 rolls for the unenchanted, adult variants spawned by this server.
fn rewards(name: &str, player: bool, rng: &mut impl Rng) -> (Vec<(u16, u32)>, u32) {
    let mut items = Vec::new();
    let mut add = |item: Item, amount: u32| {
        if amount > 0 {
            items.push((item.id, amount));
        }
    };
    match name {
        "zombie" | "husk" | "zombie_villager" | "zombie_horse" | "drowned" => {
            add(Item::ROTTEN_FLESH, rng.gen_range(0..=2));
            if player && name == "drowned" {
                if rng.gen_bool(0.11) {
                    add(Item::COPPER_INGOT, 1);
                }
            } else if player && name != "zombie_horse" && rng.gen_bool(0.025) {
                add(
                    [Item::IRON_INGOT, Item::CARROT, Item::POTATO][rng.gen_range(0..3)].clone(),
                    1,
                );
            }
        }
        "zombified_piglin" => {
            add(Item::ROTTEN_FLESH, rng.gen_range(0..=1));
            add(Item::GOLD_NUGGET, rng.gen_range(0..=1));
            if player && rng.gen_bool(0.025) {
                add(Item::GOLD_INGOT, 1);
            }
        }
        "skeleton" | "stray" | "bogged" => {
            add(Item::ARROW, rng.gen_range(0..=2));
            add(Item::BONE, rng.gen_range(0..=2));
            if name != "skeleton" && player {
                add(Item::TIPPED_ARROW, rng.gen_range(0..=1));
            }
        }
        "wither_skeleton" => {
            add(Item::BONE, rng.gen_range(0..=2));
            if rng.gen_ratio(1, 3) {
                add(Item::COAL, 1);
            }
            if player && rng.gen_bool(0.025) {
                add(Item::WITHER_SKELETON_SKULL, 1);
            }
        }
        "spider" | "cave_spider" => {
            add(Item::STRING, rng.gen_range(0..=2));
            if player && rng.gen_ratio(1, 3) {
                add(Item::SPIDER_EYE, 1);
            }
        }
        "witch" => {
            for _ in 0..rng.gen_range(1..=3) {
                let pool = [
                    Item::GLOWSTONE_DUST,
                    Item::SUGAR,
                    Item::SPIDER_EYE,
                    Item::GLASS_BOTTLE,
                    Item::GUNPOWDER,
                    Item::STICK,
                    Item::STICK,
                ];
                add(pool[rng.gen_range(0..7)].clone(), rng.gen_range(0..=2));
            }
            add(Item::REDSTONE, rng.gen_range(4..=8));
        }
        "cow" | "mooshroom" => {
            add(Item::BEEF, rng.gen_range(1..=3));
            add(Item::LEATHER, rng.gen_range(0..=2));
        }
        "sheep" => {
            add(Item::WHITE_WOOL, 1);
            add(Item::MUTTON, rng.gen_range(1..=2));
        }
        "chicken" => {
            add(Item::CHICKEN, 1);
            add(Item::FEATHER, rng.gen_range(0..=2));
        }
        "hoglin" => {
            add(Item::PORKCHOP, rng.gen_range(2..=4));
            add(Item::LEATHER, rng.gen_range(0..=1));
        }
        "iron_golem" => {
            add(Item::IRON_INGOT, rng.gen_range(3..=5));
            add(Item::POPPY, rng.gen_range(0..=2));
        }
        "rabbit" => {
            add(Item::RABBIT, 1);
            add(Item::RABBIT_HIDE, rng.gen_range(0..=1));
            if player && rng.gen_bool(0.1) {
                add(Item::RABBIT_FOOT, 1);
            }
        }
        "ghast" => {
            add(Item::GUNPOWDER, rng.gen_range(0..=2));
            add(Item::GHAST_TEAR, rng.gen_range(0..=1));
        }
        "evoker" | "vindicator" => {
            if name == "evoker" {
                add(Item::TOTEM_OF_UNDYING, 1);
            }
            if player {
                add(Item::EMERALD, rng.gen_range(0..=1));
            }
        }
        "cod" | "salmon" | "pufferfish" | "tropical_fish" => {
            add(Item::from_registry_key(name).unwrap(), 1);
            if rng.gen_bool(0.05) {
                add(Item::BONE_MEAL, 1);
            }
        }
        "polar_bear" => add(
            if rng.gen_bool(0.75) {
                Item::COD
            } else {
                Item::SALMON
            },
            rng.gen_range(0..=2),
        ),
        "guardian" | "elder_guardian" => {
            let elder = name == "elder_guardian";
            add(Item::PRISMARINE_SHARD, rng.gen_range(0..=2));
            match rng.gen_range(0..if elder { 6 } else { 5 }) {
                0 => (),
                1 | 2 => add(Item::PRISMARINE_CRYSTALS, 1),
                _ => add(Item::COD, 1),
            }
            if elder && player {
                add(Item::WET_SPONGE, 1);
            }
            if elder && rng.gen_bool(0.2) {
                add(Item::TIDE_ARMOR_TRIM_SMITHING_TEMPLATE, 1);
            }
            if player && rng.gen_bool(0.025) {
                add(
                    match rng.gen_range(0..100) {
                        0..=59 => Item::COD,
                        60..=84 => Item::SALMON,
                        85..=97 => Item::PUFFERFISH,
                        _ => Item::TROPICAL_FISH,
                    },
                    1,
                );
            }
        }
        "donkey" | "horse" | "llama" | "mule" | "trader_llama" => {
            add(Item::LEATHER, rng.gen_range(0..=2))
        }
        "magma_cube" => (),
        "slime" => add(Item::SLIME_BALL, rng.gen_range(0..=2)),
        "shulker" => add(Item::SHULKER_SHELL, rng.gen_range(0..=1)),
        "phantom" if player => add(Item::PHANTOM_MEMBRANE, rng.gen_range(0..=1)),
        "blaze" if player => add(Item::BLAZE_ROD, rng.gen_range(0..=1)),
        "breeze" if player => add(Item::BREEZE_ROD, rng.gen_range(1..=2)),
        "skeleton_horse" => add(Item::BONE, rng.gen_range(0..=2)),
        "enderman" => add(Item::ENDER_PEARL, rng.gen_range(0..=1)),
        "creeper" => add(Item::GUNPOWDER, rng.gen_range(0..=2)),
        "dolphin" => add(Item::COD, rng.gen_range(0..=1)),
        "snow_golem" => add(Item::SNOWBALL, rng.gen_range(0..=15)),
        "squid" => add(Item::INK_SAC, rng.gen_range(1..=3)),
        "glow_squid" => add(Item::GLOW_INK_SAC, rng.gen_range(1..=3)),
        "pig" => add(Item::PORKCHOP, rng.gen_range(1..=3)),
        "turtle" => add(Item::SEAGRASS, rng.gen_range(0..=2)),
        "zoglin" => add(Item::ROTTEN_FLESH, rng.gen_range(1..=3)),
        "parrot" => add(Item::FEATHER, rng.gen_range(1..=2)),
        "cat" => add(Item::STRING, rng.gen_range(0..=2)),
        "strider" => add(Item::STRING, rng.gen_range(2..=5)),
        "panda" => add(Item::BAMBOO, 1),
        "ravager" => add(Item::SADDLE, 1),
        "warden" => add(Item::SCULK_CATALYST, 1),
        "wither" => add(Item::NETHER_STAR, 1),
        _ => (),
    }
    let xp = match name {
        "wither" => 50,
        "ender_dragon" => 500,
        _ if !player => 0,
        "ravager" | "piglin_brute" => 20,
        "blaze" | "elder_guardian" | "guardian" | "evoker" | "breeze" => 10,
        "endermite" => 3,
        "slime" | "magma_cube" => 1,
        "armadillo" | "axolotl" | "bee" | "camel" | "cat" | "chicken" | "cod" | "cow"
        | "dolphin" | "donkey" | "fox" | "frog" | "glow_squid" | "goat" | "horse" | "llama"
        | "mooshroom" | "mule" | "ocelot" | "panda" | "parrot" | "pig" | "polar_bear"
        | "pufferfish" | "rabbit" | "salmon" | "sheep" | "skeleton_horse" | "sniffer" | "squid"
        | "strider" | "trader_llama" | "tropical_fish" | "turtle" | "wolf" | "zombie_horse" => {
            rng.gen_range(1..=3)
        }
        "allay" | "armor_stand" | "bat" | "creaking" | "iron_golem" | "snow_golem" | "tadpole"
        | "villager" | "wandering_trader" => 0,
        _ => 5,
    };
    (items, xp)
}

pub(super) async fn spawn(entity: &Entity, player: bool) {
    if entity.entity_type.max_health.is_none() {
        return;
    }
    let (items, xp) = rewards(
        entity.entity_type.resource_name,
        player,
        &mut rand::thread_rng(),
    );
    let world = entity.world.read().await.clone();
    if !world
        .gamerules
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .do_mob_loot
    {
        return;
    }
    let pos = entity.pos.load();
    for (id, count) in items {
        let item =
            Arc::new(ItemEntity::new(world.create_entity(pos, EntityType::ITEM), id, count).await);
        world.spawn_entity(item.clone()).await;
        item.send_meta_packet().await;
    }
    ExperienceOrbEntity::spawn(&world, pos, xp).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;
    #[test]
    fn mob_rewards_follow_kill_credit_and_ranges() {
        let mut rng = rand::rngs::StdRng::seed_from_u64(769);
        for _ in 0..512 {
            let (drops, xp) = rewards("cow", true, &mut rng);
            assert!((1..=3).contains(&xp));
            assert!(
                drops
                    .iter()
                    .any(|&(id, n)| id == Item::BEEF.id && (1..=3).contains(&n))
            );
            assert_eq!(rewards("zombie", true, &mut rng).1, 5);
            assert_eq!(rewards("blaze", false, &mut rng), (vec![], 0));
            assert_eq!(rewards("villager", true, &mut rng), (vec![], 0));
        }
    }
}
