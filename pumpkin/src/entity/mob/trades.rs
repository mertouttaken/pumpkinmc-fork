//! Skyblock trade pools for Java 1.21.4. Structure maps need a destination and
//! are intentionally absent. Each level draws without replacement.
use super::villager::Profession;
use crate::entity::enchanting;
use pumpkin_data::{entity::EffectType, item::Item};
use pumpkin_world::item::ItemStack;
use rand::{Rng, SeedableRng, rngs::StdRng, seq::SliceRandom};
use uuid::Uuid;

#[derive(Clone, Copy)]
enum Modifier {
    Plain,
    Book,
    Enchanted,
    Dyed,
    Stew(usize),
    Arrow,
}

// Primary item/count, secondary item/count, reward/count, stock, villager XP,
// demand multiplier and the reward component generator.
type Row = (
    &'static str,
    u8,
    &'static str,
    u8,
    &'static str,
    u8,
    i32,
    u32,
    f32,
    Modifier,
);
#[rustfmt::skip]
fn rows(profession:Profession,level:u8)-> &'static [Row] {
    use Modifier::*;
    use Profession::*;
    match (profession,level) {
        (Armorer, 1) => &[
            ("emerald", 4, "air", 0, "iron_boots", 1, 12, 1, 0.2, Plain),
            ("emerald", 9, "air", 0, "iron_chestplate", 1, 12, 1, 0.2, Plain),
            ("emerald", 5, "air", 0, "iron_helmet", 1, 12, 1, 0.2, Plain),
            ("emerald", 7, "air", 0, "iron_leggings", 1, 12, 1, 0.2, Plain),
            ("coal", 15, "air", 0, "emerald", 1, 16, 2, 0.05, Plain),
        ],
        (Armorer, 2) => &[
            ("emerald", 1, "air", 0, "chainmail_boots", 1, 12, 5, 0.2, Plain),
            ("emerald", 3, "air", 0, "chainmail_leggings", 1, 12, 5, 0.2, Plain),
            ("emerald", 36, "air", 0, "bell", 1, 12, 5, 0.2, Plain),
            ("iron_ingot", 4, "air", 0, "emerald", 1, 12, 10, 0.05, Plain),
        ],
        (Armorer, 3) => &[
            ("diamond", 1, "air", 0, "emerald", 1, 12, 20, 0.05, Plain),
            ("emerald", 4, "air", 0, "chainmail_chestplate", 1, 12, 10, 0.2, Plain),
            ("emerald", 1, "air", 0, "chainmail_helmet", 1, 12, 10, 0.2, Plain),
            ("emerald", 5, "air", 0, "shield", 1, 12, 10, 0.2, Plain),
            ("lava_bucket", 1, "air", 0, "emerald", 1, 12, 20, 0.05, Plain),
        ],
        (Armorer, 4) => &[
            ("emerald", 8, "air", 0, "diamond_boots", 1, 3, 15, 0.2, Enchanted),
            ("emerald", 14, "air", 0, "diamond_leggings", 1, 3, 15, 0.2, Enchanted),
        ],
        (Armorer, 5) => &[
            ("emerald", 16, "air", 0, "diamond_chestplate", 1, 3, 30, 0.2, Enchanted),
            ("emerald", 8, "air", 0, "diamond_helmet", 1, 3, 30, 0.2, Enchanted),
        ],
        (Butcher, 1) => &[
            ("chicken", 14, "air", 0, "emerald", 1, 16, 2, 0.05, Plain),
            ("emerald", 1, "air", 0, "rabbit_stew", 1, 12, 1, 0.05, Plain),
            ("porkchop", 7, "air", 0, "emerald", 1, 16, 2, 0.05, Plain),
            ("rabbit", 4, "air", 0, "emerald", 1, 16, 2, 0.05, Plain),
        ],
        (Butcher, 2) => &[
            ("coal", 15, "air", 0, "emerald", 1, 16, 2, 0.05, Plain),
            ("emerald", 1, "air", 0, "cooked_chicken", 8, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "cooked_porkchop", 5, 16, 5, 0.05, Plain),
        ],
        (Butcher, 3) => &[
            ("beef", 10, "air", 0, "emerald", 1, 16, 20, 0.05, Plain),
            ("mutton", 7, "air", 0, "emerald", 1, 16, 20, 0.05, Plain),
        ],
        (Butcher, 4) => &[
            ("dried_kelp_block", 10, "air", 0, "emerald", 1, 12, 30, 0.05, Plain),
        ],
        (Butcher, 5) => &[
            ("sweet_berries", 10, "air", 0, "emerald", 1, 12, 30, 0.05, Plain),
        ],
        (Cartographer, 1) => &[
            ("emerald", 7, "air", 0, "map", 1, 12, 1, 0.05, Plain),
            ("paper", 24, "air", 0, "emerald", 1, 12, 2, 0.05, Plain),
        ],
        (Cartographer, 2) => &[
            ("glass_pane", 11, "air", 0, "emerald", 1, 12, 10, 0.05, Plain),
        ],
        (Cartographer, 3) => &[
            ("compass", 1, "air", 0, "emerald", 1, 12, 20, 0.05, Plain),
        ],
        (Cartographer, 4) => &[
            ("emerald", 2, "air", 0, "black_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 2, "air", 0, "blue_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 2, "air", 0, "brown_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 2, "air", 0, "cyan_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 2, "air", 0, "gray_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 2, "air", 0, "green_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 7, "air", 0, "item_frame", 1, 12, 15, 0.05, Plain),
            ("emerald", 2, "air", 0, "light_blue_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 2, "air", 0, "lime_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 2, "air", 0, "magenta_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 2, "air", 0, "orange_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 2, "air", 0, "pink_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 2, "air", 0, "purple_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 2, "air", 0, "red_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 2, "air", 0, "white_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 2, "air", 0, "yellow_banner", 1, 12, 15, 0.05, Plain),
        ],
        (Cartographer, 5) => &[
            ("emerald", 8, "air", 0, "globe_banner_pattern", 1, 12, 30, 0.05, Plain),
        ],
        (Cleric, 1) => &[
            ("emerald", 1, "air", 0, "redstone", 2, 12, 1, 0.05, Plain),
            ("rotten_flesh", 32, "air", 0, "emerald", 1, 16, 2, 0.05, Plain),
        ],
        (Cleric, 2) => &[
            ("emerald", 1, "air", 0, "lapis_lazuli", 1, 12, 5, 0.05, Plain),
            ("gold_ingot", 3, "air", 0, "emerald", 1, 12, 10, 0.05, Plain),
        ],
        (Cleric, 3) => &[
            ("emerald", 4, "air", 0, "glowstone", 1, 12, 10, 0.05, Plain),
            ("rabbit_foot", 2, "air", 0, "emerald", 1, 12, 20, 0.05, Plain),
        ],
        (Cleric, 4) => &[
            ("emerald", 5, "air", 0, "ender_pearl", 1, 12, 15, 0.05, Plain),
            ("glass_bottle", 9, "air", 0, "emerald", 1, 12, 30, 0.05, Plain),
            ("turtle_scute", 4, "air", 0, "emerald", 1, 12, 30, 0.05, Plain),
        ],
        (Cleric, 5) => &[
            ("emerald", 3, "air", 0, "experience_bottle", 1, 12, 30, 0.05, Plain),
            ("nether_wart", 22, "air", 0, "emerald", 1, 12, 30, 0.05, Plain),
        ],
        (Farmer, 1) => &[
            ("beetroot", 15, "air", 0, "emerald", 1, 16, 2, 0.05, Plain),
            ("carrot", 22, "air", 0, "emerald", 1, 16, 2, 0.05, Plain),
            ("emerald", 1, "air", 0, "bread", 6, 16, 1, 0.05, Plain),
            ("potato", 26, "air", 0, "emerald", 1, 16, 2, 0.05, Plain),
            ("wheat", 20, "air", 0, "emerald", 1, 16, 2, 0.05, Plain),
        ],
        (Farmer, 2) => &[
            ("emerald", 1, "air", 0, "apple", 4, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "pumpkin_pie", 4, 12, 5, 0.05, Plain),
            ("pumpkin", 6, "air", 0, "emerald", 1, 12, 10, 0.05, Plain),
        ],
        (Farmer, 3) => &[
            ("emerald", 3, "air", 0, "cookie", 18, 12, 10, 0.05, Plain),
            ("melon", 4, "air", 0, "emerald", 1, 12, 20, 0.05, Plain),
        ],
        (Farmer, 4) => &[
            ("emerald", 3, "air", 0, "cake", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "suspicious_stew", 1, 12, 15, 0.05, Stew(0)),
            ("emerald", 1, "air", 0, "suspicious_stew", 1, 12, 15, 0.05, Stew(1)),
            ("emerald", 1, "air", 0, "suspicious_stew", 1, 12, 15, 0.05, Stew(2)),
            ("emerald", 1, "air", 0, "suspicious_stew", 1, 12, 15, 0.05, Stew(3)),
            ("emerald", 1, "air", 0, "suspicious_stew", 1, 12, 15, 0.05, Stew(4)),
            ("emerald", 1, "air", 0, "suspicious_stew", 1, 12, 15, 0.05, Stew(5)),
        ],
        (Farmer, 5) => &[
            ("emerald", 4, "air", 0, "glistering_melon_slice", 3, 12, 30, 0.05, Plain),
            ("emerald", 3, "air", 0, "golden_carrot", 3, 12, 30, 0.05, Plain),
        ],
        (Fisherman, 1) => &[
            ("coal", 10, "air", 0, "emerald", 1, 16, 2, 0.05, Plain),
            ("emerald", 3, "air", 0, "cod_bucket", 1, 16, 1, 0.05, Plain),
            ("emerald", 1, "cod", 6, "cooked_cod", 6, 16, 1, 0.05, Plain),
            ("string", 20, "air", 0, "emerald", 1, 16, 2, 0.05, Plain),
        ],
        (Fisherman, 2) => &[
            ("cod", 15, "air", 0, "emerald", 1, 16, 10, 0.05, Plain),
            ("emerald", 2, "air", 0, "campfire", 1, 12, 5, 0.05, Plain),
            ("emerald", 1, "salmon", 6, "cooked_salmon", 6, 16, 5, 0.05, Plain),
        ],
        (Fisherman, 3) => &[
            ("emerald", 3, "air", 0, "fishing_rod", 1, 3, 10, 0.2, Enchanted),
            ("salmon", 13, "air", 0, "emerald", 1, 16, 20, 0.05, Plain),
        ],
        (Fisherman, 4) => &[
            ("tropical_fish", 6, "air", 0, "emerald", 1, 12, 30, 0.05, Plain),
        ],
        (Fisherman, 5) => &[
            ("oak_boat", 1, "air", 0, "emerald", 1, 12, 30, 0.05, Plain),
            ("pufferfish", 4, "air", 0, "emerald", 1, 12, 30, 0.05, Plain),
        ],
        (Fletcher, 1) => &[
            ("emerald", 1, "air", 0, "arrow", 16, 12, 1, 0.05, Plain),
            ("emerald", 1, "gravel", 10, "flint", 10, 12, 1, 0.05, Plain),
            ("stick", 32, "air", 0, "emerald", 1, 16, 2, 0.05, Plain),
        ],
        (Fletcher, 2) => &[
            ("emerald", 2, "air", 0, "bow", 1, 12, 5, 0.05, Plain),
            ("flint", 26, "air", 0, "emerald", 1, 12, 10, 0.05, Plain),
        ],
        (Fletcher, 3) => &[
            ("emerald", 3, "air", 0, "crossbow", 1, 12, 10, 0.05, Plain),
            ("string", 14, "air", 0, "emerald", 1, 16, 20, 0.05, Plain),
        ],
        (Fletcher, 4) => &[
            ("emerald", 2, "air", 0, "bow", 1, 3, 15, 0.05, Enchanted),
            ("feather", 24, "air", 0, "emerald", 1, 16, 30, 0.05, Plain),
        ],
        (Fletcher, 5) => &[
            ("emerald", 2, "arrow", 5, "tipped_arrow", 5, 12, 30, 0.05, Arrow),
            ("emerald", 3, "air", 0, "crossbow", 1, 3, 15, 0.05, Enchanted),
            ("tripwire_hook", 8, "air", 0, "emerald", 1, 12, 30, 0.05, Plain),
        ],
        (Leatherworker, 1) => &[
            ("emerald", 7, "air", 0, "leather_chestplate", 1, 12, 1, 0.2, Dyed),
            ("emerald", 3, "air", 0, "leather_leggings", 1, 12, 1, 0.2, Dyed),
            ("leather", 6, "air", 0, "emerald", 1, 16, 2, 0.05, Plain),
        ],
        (Leatherworker, 2) => &[
            ("emerald", 4, "air", 0, "leather_boots", 1, 12, 5, 0.2, Dyed),
            ("emerald", 5, "air", 0, "leather_helmet", 1, 12, 5, 0.2, Dyed),
            ("flint", 26, "air", 0, "emerald", 1, 12, 10, 0.05, Plain),
        ],
        (Leatherworker, 3) => &[
            ("emerald", 7, "air", 0, "leather_chestplate", 1, 12, 1, 0.2, Dyed),
            ("rabbit_hide", 9, "air", 0, "emerald", 1, 12, 20, 0.05, Plain),
        ],
        (Leatherworker, 4) => &[
            ("emerald", 6, "air", 0, "leather_horse_armor", 1, 12, 15, 0.2, Dyed),
            ("turtle_scute", 4, "air", 0, "emerald", 1, 12, 30, 0.05, Plain),
        ],
        (Leatherworker, 5) => &[
            ("emerald", 5, "air", 0, "leather_helmet", 1, 12, 5, 0.2, Dyed),
            ("emerald", 6, "air", 0, "saddle", 1, 12, 30, 0.2, Plain),
        ],
        (Librarian, 1) => &[
            ("emerald", 0, "book", 1, "enchanted_book", 1, 12, 1, 0.2, Book),
            ("emerald", 9, "air", 0, "bookshelf", 1, 12, 1, 0.05, Plain),
            ("paper", 24, "air", 0, "emerald", 1, 16, 2, 0.05, Plain),
        ],
        (Librarian, 2) => &[
            ("book", 4, "air", 0, "emerald", 1, 12, 10, 0.05, Plain),
            ("emerald", 0, "book", 1, "enchanted_book", 1, 12, 5, 0.2, Book),
            ("emerald", 1, "air", 0, "lantern", 1, 12, 5, 0.05, Plain),
        ],
        (Librarian, 3) => &[
            ("emerald", 0, "book", 1, "enchanted_book", 1, 12, 10, 0.2, Book),
            ("emerald", 1, "air", 0, "glass", 4, 12, 10, 0.05, Plain),
            ("ink_sac", 5, "air", 0, "emerald", 1, 12, 20, 0.05, Plain),
        ],
        (Librarian, 4) => &[
            ("emerald", 0, "book", 1, "enchanted_book", 1, 12, 15, 0.2, Book),
            ("emerald", 5, "air", 0, "clock", 1, 12, 15, 0.05, Plain),
            ("emerald", 4, "air", 0, "compass", 1, 12, 15, 0.05, Plain),
            ("writable_book", 2, "air", 0, "emerald", 1, 12, 30, 0.05, Plain),
        ],
        (Librarian, 5) => &[
            ("emerald", 20, "air", 0, "name_tag", 1, 12, 30, 0.05, Plain),
        ],
        (Mason, 1) => &[
            ("clay_ball", 10, "air", 0, "emerald", 1, 16, 2, 0.05, Plain),
            ("emerald", 1, "air", 0, "brick", 10, 16, 1, 0.05, Plain),
        ],
        (Mason, 2) => &[
            ("emerald", 1, "air", 0, "chiseled_stone_bricks", 4, 16, 5, 0.05, Plain),
            ("stone", 20, "air", 0, "emerald", 1, 16, 10, 0.05, Plain),
        ],
        (Mason, 3) => &[
            ("andesite", 16, "air", 0, "emerald", 1, 16, 20, 0.05, Plain),
            ("diorite", 16, "air", 0, "emerald", 1, 16, 20, 0.05, Plain),
            ("emerald", 1, "air", 0, "dripstone_block", 4, 16, 10, 0.05, Plain),
            ("emerald", 1, "air", 0, "polished_andesite", 4, 16, 10, 0.05, Plain),
            ("emerald", 1, "air", 0, "polished_diorite", 4, 16, 10, 0.05, Plain),
            ("emerald", 1, "air", 0, "polished_granite", 4, 16, 10, 0.05, Plain),
            ("granite", 16, "air", 0, "emerald", 1, 16, 20, 0.05, Plain),
        ],
        (Mason, 4) => &[
            ("emerald", 1, "air", 0, "black_glazed_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "black_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "blue_glazed_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "blue_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "brown_glazed_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "brown_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "cyan_glazed_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "cyan_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "gray_glazed_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "gray_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "green_glazed_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "green_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "light_blue_glazed_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "light_blue_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "light_gray_glazed_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "light_gray_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "lime_glazed_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "lime_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "magenta_glazed_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "magenta_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "orange_glazed_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "orange_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "pink_glazed_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "pink_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "purple_glazed_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "purple_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "red_glazed_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "red_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "white_glazed_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "white_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "yellow_glazed_terracotta", 1, 12, 15, 0.05, Plain),
            ("emerald", 1, "air", 0, "yellow_terracotta", 1, 12, 15, 0.05, Plain),
            ("quartz", 12, "air", 0, "emerald", 1, 12, 30, 0.05, Plain),
        ],
        (Mason, 5) => &[
            ("emerald", 1, "air", 0, "quartz_block", 1, 12, 30, 0.05, Plain),
            ("emerald", 1, "air", 0, "quartz_pillar", 1, 12, 30, 0.05, Plain),
        ],
        (Shepherd, 1) => &[
            ("black_wool", 18, "air", 0, "emerald", 1, 16, 2, 0.05, Plain),
            ("brown_wool", 18, "air", 0, "emerald", 1, 16, 2, 0.05, Plain),
            ("emerald", 2, "air", 0, "shears", 1, 12, 1, 0.05, Plain),
            ("gray_wool", 18, "air", 0, "emerald", 1, 16, 2, 0.05, Plain),
            ("white_wool", 18, "air", 0, "emerald", 1, 16, 2, 0.05, Plain),
        ],
        (Shepherd, 2) => &[
            ("black_dye", 12, "air", 0, "emerald", 1, 16, 10, 0.05, Plain),
            ("emerald", 1, "air", 0, "black_carpet", 4, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "black_wool", 1, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "blue_carpet", 4, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "blue_wool", 1, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "brown_carpet", 4, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "brown_wool", 1, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "cyan_carpet", 4, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "cyan_wool", 1, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "gray_carpet", 4, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "gray_wool", 1, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "green_carpet", 4, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "green_wool", 1, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "light_blue_carpet", 4, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "light_blue_wool", 1, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "light_gray_carpet", 4, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "light_gray_wool", 1, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "lime_carpet", 4, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "lime_wool", 1, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "magenta_carpet", 4, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "magenta_wool", 1, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "orange_carpet", 4, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "orange_wool", 1, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "pink_carpet", 4, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "pink_wool", 1, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "purple_carpet", 4, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "purple_wool", 1, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "red_carpet", 4, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "red_wool", 1, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "white_carpet", 4, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "white_wool", 1, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "yellow_carpet", 4, 16, 5, 0.05, Plain),
            ("emerald", 1, "air", 0, "yellow_wool", 1, 16, 5, 0.05, Plain),
            ("gray_dye", 12, "air", 0, "emerald", 1, 16, 10, 0.05, Plain),
            ("light_blue_dye", 12, "air", 0, "emerald", 1, 16, 10, 0.05, Plain),
            ("lime_dye", 12, "air", 0, "emerald", 1, 16, 10, 0.05, Plain),
            ("white_dye", 12, "air", 0, "emerald", 1, 16, 10, 0.05, Plain),
        ],
        (Shepherd, 3) => &[
            ("emerald", 3, "air", 0, "black_bed", 1, 12, 10, 0.05, Plain),
            ("emerald", 3, "air", 0, "blue_bed", 1, 12, 10, 0.05, Plain),
            ("emerald", 3, "air", 0, "brown_bed", 1, 12, 10, 0.05, Plain),
            ("emerald", 3, "air", 0, "cyan_bed", 1, 12, 10, 0.05, Plain),
            ("emerald", 3, "air", 0, "gray_bed", 1, 12, 10, 0.05, Plain),
            ("emerald", 3, "air", 0, "green_bed", 1, 12, 10, 0.05, Plain),
            ("emerald", 3, "air", 0, "light_blue_bed", 1, 12, 10, 0.05, Plain),
            ("emerald", 3, "air", 0, "light_gray_bed", 1, 12, 10, 0.05, Plain),
            ("emerald", 3, "air", 0, "lime_bed", 1, 12, 10, 0.05, Plain),
            ("emerald", 3, "air", 0, "magenta_bed", 1, 12, 10, 0.05, Plain),
            ("emerald", 3, "air", 0, "orange_bed", 1, 12, 10, 0.05, Plain),
            ("emerald", 3, "air", 0, "pink_bed", 1, 12, 10, 0.05, Plain),
            ("emerald", 3, "air", 0, "purple_bed", 1, 12, 10, 0.05, Plain),
            ("emerald", 3, "air", 0, "red_bed", 1, 12, 10, 0.05, Plain),
            ("emerald", 3, "air", 0, "white_bed", 1, 12, 10, 0.05, Plain),
            ("emerald", 3, "air", 0, "yellow_bed", 1, 12, 10, 0.05, Plain),
            ("light_gray_dye", 12, "air", 0, "emerald", 1, 16, 20, 0.05, Plain),
            ("orange_dye", 12, "air", 0, "emerald", 1, 16, 20, 0.05, Plain),
            ("pink_dye", 12, "air", 0, "emerald", 1, 16, 20, 0.05, Plain),
            ("red_dye", 12, "air", 0, "emerald", 1, 16, 20, 0.05, Plain),
            ("yellow_dye", 12, "air", 0, "emerald", 1, 16, 20, 0.05, Plain),
        ],
        (Shepherd, 4) => &[
            ("blue_dye", 12, "air", 0, "emerald", 1, 16, 30, 0.05, Plain),
            ("brown_dye", 12, "air", 0, "emerald", 1, 16, 30, 0.05, Plain),
            ("cyan_dye", 12, "air", 0, "emerald", 1, 16, 30, 0.05, Plain),
            ("emerald", 3, "air", 0, "black_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 3, "air", 0, "blue_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 3, "air", 0, "brown_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 3, "air", 0, "cyan_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 3, "air", 0, "gray_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 3, "air", 0, "green_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 3, "air", 0, "light_blue_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 3, "air", 0, "light_gray_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 3, "air", 0, "lime_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 3, "air", 0, "magenta_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 3, "air", 0, "orange_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 3, "air", 0, "pink_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 3, "air", 0, "purple_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 3, "air", 0, "red_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 3, "air", 0, "white_banner", 1, 12, 15, 0.05, Plain),
            ("emerald", 3, "air", 0, "yellow_banner", 1, 12, 15, 0.05, Plain),
            ("green_dye", 12, "air", 0, "emerald", 1, 16, 30, 0.05, Plain),
            ("magenta_dye", 12, "air", 0, "emerald", 1, 16, 30, 0.05, Plain),
            ("purple_dye", 12, "air", 0, "emerald", 1, 16, 30, 0.05, Plain),
        ],
        (Shepherd, 5) => &[
            ("emerald", 2, "air", 0, "painting", 3, 12, 30, 0.05, Plain),
        ],
        (Toolsmith, 1) => &[
            ("coal", 15, "air", 0, "emerald", 1, 16, 2, 0.05, Plain),
            ("emerald", 1, "air", 0, "stone_axe", 1, 12, 1, 0.2, Plain),
            ("emerald", 1, "air", 0, "stone_hoe", 1, 12, 1, 0.2, Plain),
            ("emerald", 1, "air", 0, "stone_pickaxe", 1, 12, 1, 0.2, Plain),
            ("emerald", 1, "air", 0, "stone_shovel", 1, 12, 1, 0.2, Plain),
        ],
        (Toolsmith, 2) => &[
            ("emerald", 36, "air", 0, "bell", 1, 12, 5, 0.2, Plain),
            ("iron_ingot", 4, "air", 0, "emerald", 1, 12, 10, 0.05, Plain),
        ],
        (Toolsmith, 3) => &[
            ("emerald", 4, "air", 0, "diamond_hoe", 1, 3, 10, 0.2, Plain),
            ("emerald", 1, "air", 0, "iron_axe", 1, 3, 10, 0.2, Enchanted),
            ("emerald", 3, "air", 0, "iron_pickaxe", 1, 3, 10, 0.2, Enchanted),
            ("emerald", 2, "air", 0, "iron_shovel", 1, 3, 10, 0.2, Enchanted),
            ("flint", 30, "air", 0, "emerald", 1, 12, 20, 0.05, Plain),
        ],
        (Toolsmith, 4) => &[
            ("diamond", 1, "air", 0, "emerald", 1, 12, 30, 0.05, Plain),
            ("emerald", 12, "air", 0, "diamond_axe", 1, 3, 15, 0.2, Enchanted),
            ("emerald", 5, "air", 0, "diamond_shovel", 1, 3, 15, 0.2, Enchanted),
        ],
        (Toolsmith, 5) => &[
            ("emerald", 13, "air", 0, "diamond_pickaxe", 1, 3, 30, 0.2, Enchanted),
        ],
        (Weaponsmith, 1) => &[
            ("coal", 15, "air", 0, "emerald", 1, 16, 2, 0.05, Plain),
            ("emerald", 2, "air", 0, "iron_sword", 1, 12, 1, 0.2, Enchanted),
            ("emerald", 3, "air", 0, "iron_axe", 1, 12, 1, 0.2, Plain),
        ],
        (Weaponsmith, 2) => &[
            ("emerald", 36, "air", 0, "bell", 1, 12, 5, 0.2, Plain),
            ("iron_ingot", 4, "air", 0, "emerald", 1, 12, 10, 0.05, Plain),
        ],
        (Weaponsmith, 3) => &[
            ("flint", 24, "air", 0, "emerald", 1, 12, 20, 0.05, Plain),
        ],
        (Weaponsmith, 4) => &[
            ("diamond", 1, "air", 0, "emerald", 1, 12, 30, 0.05, Plain),
            ("emerald", 12, "air", 0, "diamond_axe", 1, 3, 15, 0.2, Enchanted),
        ],
        (Weaponsmith, 5) => &[
            ("emerald", 8, "air", 0, "diamond_sword", 1, 3, 30, 0.2, Enchanted),
        ],
        _ => &[],
    }
}

#[derive(Clone)]
pub(crate) struct Trade {
    pub base: u8,
    pub special_price: i32,
    pub cost: ItemStack,
    pub second: Option<ItemStack>,
    pub result: ItemStack,
    pub limit: i32,
    pub xp: u32,
    pub demand: i32,
    pub multiplier: f32,
}

impl Trade {
    pub fn price_for(&mut self, reputation: i16) {
        self.special_price = -((f32::from(reputation) * self.multiplier).floor() as i32);
        let extra =
            (f32::from(self.base) * self.demand.max(0) as f32 * self.multiplier).floor() as i32;
        let price = i32::from(self.base)
            .saturating_add(extra)
            .saturating_add(self.special_price);
        self.cost.item_count =
            price.clamp(1, i32::from(self.cost.item.components.max_stack_size)) as u8;
    }

    pub fn same_as(&self, other: &Self) -> bool {
        self.base == other.base
            && self.special_price == other.special_price
            && self.multiplier == other.multiplier
            && self.cost == other.cost
            && self.cost.item_count == other.cost.item_count
            && self.second == other.second
            && self.second.as_ref().map(|s| s.item_count)
                == other.second.as_ref().map(|s| s.item_count)
            && self.result == other.result
            && self.result.item_count == other.result.item_count
            && self.limit == other.limit
            && self.xp == other.xp
            && self.demand == other.demand
    }

    pub fn accepts(&self, slots: &[&mut Option<ItemStack>]) -> bool {
        slots[0]
            .as_ref()
            .is_some_and(|s| s == &self.cost && s.item_count >= self.cost.item_count)
            && match (&self.second, slots[1].as_ref()) {
                (None, None) => true,
                (Some(cost), Some(s)) => cost == s && s.item_count >= cost.item_count,
                _ => false,
            }
    }
}

fn make(row: &Row, seed: u64, demand: i32) -> Option<Trade> {
    let &(first, mut base, second, count, reward, amount, stock, xp, multiplier, modifier) = row;
    let mut rng = StdRng::seed_from_u64(seed);
    let mut result = ItemStack::new(amount, Item::from_registry_key(reward)?);
    match modifier {
        Modifier::Plain => {}
        Modifier::Book => {
            let (payment, book) = enchanting::librarian_book(seed);
            base = payment.item_count;
            result = book;
        }
        Modifier::Enchanted => {
            let power = rng.gen_range(5..=19);
            base += power;
            enchanting::trade_equipment(&mut result, power, seed);
        }
        Modifier::Dyed => {
            let rgb = rng.gen_range(0..=0xffffffu32);
            let mut payload = rgb.to_be_bytes().to_vec();
            payload.push(1);
            result.patch.added.push((34, payload));
        }
        Modifier::Stew(index) => {
            use EffectType::*;
            let (effect, ticks) = [
                (NightVision, 100u16),
                (JumpBoost, 160),
                (Weakness, 140),
                (Blindness, 120),
                (Poison, 280),
                (Saturation, 7),
            ][index];
            let mut payload = vec![1, effect as u8];
            if ticks >= 128 {
                payload.extend([ticks as u8 | 128, (ticks >> 7) as u8]);
            } else {
                payload.push(ticks as u8);
            }
            result.patch.added.push((42, payload));
        }
        Modifier::Arrow => {
            let potion = rng.gen_range(4..=45);
            result.patch.added.push((41, vec![1, potion, 0, 0, 0]));
        }
    }
    let item = Item::from_registry_key(first)?;
    let cost = ItemStack::new(base, item);
    let second = if count == 0 {
        None
    } else {
        Some(ItemStack::new(count, Item::from_registry_key(second)?))
    };
    let mut trade = Trade {
        base,
        special_price: 0,
        cost,
        second,
        result,
        limit: stock.min(
            pumpkin_config::advanced_config()
                .mob_ai
                .villager_trade_limit,
        ),
        xp,
        demand,
        multiplier,
    };
    trade.price_for(0);
    Some(trade)
}

impl Profession {
    pub(crate) fn offers(self, level: u8, id: Uuid, demand: &[i32]) -> Vec<Trade> {
        let (hi, lo) = id.as_u64_pair();
        let mut offers = Vec::new();
        for tier in 1..=level.min(5) {
            let mut rng = StdRng::seed_from_u64(hi.rotate_left(17) ^ lo ^ u64::from(tier));
            let pool = rows(self, tier);
            let selected = pool.choose_multiple(&mut rng, 2).collect::<Vec<_>>();
            for row in selected {
                if let Some(trade) = make(
                    row,
                    rng.r#gen(),
                    demand.get(offers.len()).copied().unwrap_or(0),
                ) {
                    offers.push(trade);
                }
            }
        }
        offers
    }
}
