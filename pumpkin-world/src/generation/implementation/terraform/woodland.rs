//! Biome choices adapted from TerraformGenerator flat biome handlers
//! (Apache-2.0). Tree geometry is original, bounded and chunk-local.
use super::*;

#[derive(Clone, Copy, PartialEq)]
enum Tree {
    Birch,
    Spruce,
    Cherry,
    Acacia,
}

impl Tree {
    fn for_biome(biome: Biome) -> Option<Self> {
        use Biome::*;
        match biome {
            BirchForest | OldGrowthBirchForest => Some(Self::Birch),
            Taiga | SnowyTaiga | OldGrowthSpruceTaiga | OldGrowthPineTaiga => Some(Self::Spruce),
            CherryGrove => Some(Self::Cherry),
            Savanna | SavannaPlateau | WindsweptSavanna => Some(Self::Acacia),
            _ => None,
        }
    }
    fn log(self) -> Block {
        match self {
            Self::Birch => Block::BIRCH_LOG,
            Self::Spruce => Block::SPRUCE_LOG,
            Self::Cherry => Block::CHERRY_LOG,
            Self::Acacia => Block::ACACIA_LOG,
        }
    }
    fn leaf(self, distance: i32) -> u16 {
        static STATES: LazyLock<[[u16; 6]; 4]> = LazyLock::new(|| {
            [
                Block::BIRCH_LEAVES,
                Block::SPRUCE_LEAVES,
                Block::CHERRY_LEAVES,
                Block::ACACIA_LEAVES,
            ]
            .map(|block| {
                std::array::from_fn(|i| {
                    block
                        .with_property_values(
                            block.default_state_id,
                            &[("distance", &(i + 1).to_string())],
                        )
                        .unwrap_or(block.default_state_id)
                })
            })
        });
        STATES[self as usize][(distance - 1) as usize]
    }
    fn cover(self, roll: i32) -> Option<Block> {
        match (self, roll) {
            (Self::Birch, 0) => Some(Block::LILY_OF_THE_VALLEY),
            (Self::Birch, 1..=9) | (Self::Acacia, 0..=17) => Some(Block::SHORT_GRASS),
            (Self::Spruce, 0..=1) => Some(Block::SWEET_BERRY_BUSH),
            (Self::Spruce, 2..=13) => Some(Block::FERN),
            (Self::Cherry, 0..=15) => Some(Block::PINK_PETALS),
            (Self::Cherry, 16..=19) => Some(Block::SHORT_GRASS),
            _ => None,
        }
    }
}

fn soil(id: u16) -> bool {
    [
        Block::GRASS_BLOCK.default_state_id,
        Block::DIRT.default_state_id,
        Block::PODZOL.default_state_id,
    ]
    .contains(&id)
}

pub(super) fn populate(b: &mut ChunkBlocks, land: &[Surface; 256], mut rng: LegacyRand) {
    if !land.iter().any(|s| Tree::for_biome(s.biome).is_some()) {
        return;
    }
    for _ in 0..9 {
        let x = 3 + rng.next_bounded_i32(10);
        let z = 3 + rng.next_bounded_i32(10);
        let Surface { biome, y } = land[index(x, z)];
        let Some(tree) = Tree::for_biome(biome) else {
            continue;
        };
        if !(63..=307).contains(&y)
            || !soil(state(b, x, y, z))
            || (tree == Tree::Acacia && rng.next_bounded_i32(4) != 0)
        {
            continue;
        }
        let (radius, base) = match tree {
            Tree::Birch => (2, 5),
            Tree::Spruce => (2, 7),
            Tree::Cherry => (3, 4),
            Tree::Acacia => (3, 4),
        };
        let h = base + rng.next_bounded_i32(3);
        // A complete preflight avoids partial trees on roofs, slopes and other canopies.
        if !(x - radius..=x + radius).all(|a| {
            (z - radius..=z + radius).all(|c| {
                let ground = land[index(a, c)].y;
                (ground - y).abs() <= 1 && (y + 2..=y + h + 1).all(|v| state(b, a, v, c) == 0)
            })
        }) || state(b, x, y + 1, z) != 0
        {
            continue;
        }
        put(
            b,
            x,
            y,
            z,
            if tree == Tree::Spruce {
                Block::PODZOL
            } else {
                Block::DIRT
            },
        );
        let (dx, dz) = if tree == Tree::Acacia {
            [(1, 0), (-1, 0), (0, 1), (0, -1)][rng.next_bounded_i32(4) as usize]
        } else {
            (0, 0)
        };
        for dy in 1..=h {
            let bent = dy >= h - 1;
            put(
                b,
                x + if bent { dx } else { 0 },
                y + dy,
                z + if bent { dz } else { 0 },
                tree.log(),
            );
        }
        if tree == Tree::Acacia {
            put(b, x, y + h - 1, z, tree.log());
        }
        let rings: &[i32] = match tree {
            Tree::Birch => &[1, 1, 2, 2],
            Tree::Spruce => &[0, 1, 1, 2, 1, 2, 1],
            Tree::Cherry => &[2, 3, 3, 2],
            Tree::Acacia => &[1, 2],
        };
        for (layer, &r) in rings.iter().enumerate() {
            let v = y + h + 1 - layer as i32;
            for a in -r..=r {
                for c in -r..=r {
                    let distance = a.abs() + c.abs() + i32::from(layer == 0);
                    if distance == 0 || distance > 6 || a * a + c * c > r * r + 1 {
                        continue;
                    }
                    let (u, w) = (x + dx + a, z + dz + c);
                    if state(b, u, v, w) == 0 {
                        b.set_block(at(u, v, w), tree.leaf(distance));
                    }
                }
            }
        }
    }
    for z in 0..16 {
        for x in 0..16 {
            let Surface { biome, y } = land[index(x, z)];
            let Some(tree) = Tree::for_biome(biome) else {
                continue;
            };
            if (63..319).contains(&y)
                && soil(state(b, x, y, z))
                && state(b, x, y + 1, z) == 0
                && let Some(block) = tree.cover(rng.next_bounded_i32(100))
            {
                put(b, x, y + 1, z, block);
            }
        }
    }
}
