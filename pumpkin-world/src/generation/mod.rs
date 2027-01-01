#![allow(dead_code)]

pub mod aquifer_sampler;
mod biome;
mod blender;
pub mod carver;
pub mod chunk_noise;
mod generator;
mod generic_generator;
pub mod height_limit;
pub mod height_provider;
mod implementation;
pub(crate) use implementation::terraform::structures::realms::Realm;
pub mod noise;
pub mod noise_router;
pub mod ore_sampler;
mod positions;
pub mod proto_chunk;
mod seed;
pub mod settings;
mod surface;
pub mod y_offset;

use derive_getters::Getters;
pub use generator::WorldGenerator;
use implementation::VanillaGenerator;
use pumpkin_util::random::{
    RandomDeriver, RandomImpl, legacy_rand::LegacyRand, xoroshiro128::Xoroshiro,
};
pub use seed::Seed;

use generator::GeneratorInit;

pub(crate) fn configured_generator(seed: Seed) -> Box<dyn WorldGenerator> {
    if pumpkin_config::BASIC_CONFIG.terraform_generation
        || pumpkin_config::BASIC_CONFIG.vanilla_terrain_profile
    {
        log::info!("Terraform terrain and structures enabled for new chunks");
        Box::new(VanillaGenerator::with_terraform(seed))
    } else {
        get_world_gen(seed)
    }
}

pub fn get_world_gen(seed: Seed) -> Box<dyn WorldGenerator> {
    // Keep the default constructor independent of server configuration.
    Box::new(VanillaGenerator::new(seed))
}

#[derive(Getters)]
pub struct GlobalRandomConfig {
    seed: u64,
    base_random_deriver: RandomDeriver,
    aquifier_random_deriver: RandomDeriver,
    ore_random_deriver: RandomDeriver,
}

impl GlobalRandomConfig {
    pub fn new(seed: u64, legacy: bool) -> Self {
        let random_deriver = if legacy {
            RandomDeriver::Legacy(LegacyRand::from_seed(seed).next_splitter())
        } else {
            RandomDeriver::Xoroshiro(Xoroshiro::from_seed(seed).next_splitter())
        };
        let aquifer_deriver = random_deriver
            .split_string("minecraft:aquifer")
            .next_splitter();
        let ore_deriver = random_deriver.split_string("minecraft:ore").next_splitter();
        Self {
            seed,
            base_random_deriver: random_deriver,
            aquifier_random_deriver: aquifer_deriver,
            ore_random_deriver: ore_deriver,
        }
    }
}

pub mod section_coords {
    use num_traits::PrimInt;

    #[inline]
    pub fn block_to_section<T>(coord: T) -> T
    where
        T: PrimInt,
    {
        coord >> 4
    }

    #[inline]
    pub fn section_to_block<T>(coord: T) -> T
    where
        T: PrimInt,
    {
        coord << 4
    }
}

pub mod biome_coords {
    use num_traits::PrimInt;

    #[inline]
    pub fn from_block<T>(coord: T) -> T
    where
        T: PrimInt,
    {
        coord >> 2
    }

    #[inline]
    pub fn to_block<T>(coord: T) -> T
    where
        T: PrimInt,
    {
        coord << 2
    }

    #[inline]
    pub fn from_chunk<T>(coord: T) -> T
    where
        T: PrimInt,
    {
        coord << 2
    }

    #[inline]
    pub fn to_chunk<T>(coord: T) -> T
    where
        T: PrimInt,
    {
        coord >> 2
    }
}

#[derive(PartialEq)]
pub enum Direction {
    North,
    NorthEast,
    East,
    SouthEast,
    South,
    SouthWest,
    West,
    NorthWest,
}
