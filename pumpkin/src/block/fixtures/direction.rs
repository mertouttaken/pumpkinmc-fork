//! Directional placement and shape updates. Never request a new chunk to
//! inspect a potential connection across a chunk boundary.
use super::{Block, BlockPos, D, World, dir, prop, state};
use crate::entity::ai::path::loaded_state;
use pumpkin_world::block::registry::collision_shapes;

/// Standing and wall variants share an item. Select the actual block before
/// collision checks, component handling, payment and the sign editor.
pub(crate) fn mounted_block(original: Block, item: &str, face: D) -> Option<Block> {
    let suffix = [
        "_hanging_sign",
        "_sign",
        "_banner",
        "_head",
        "_skull",
        "_fan",
    ]
    .into_iter()
    .find(|&suffix| item.ends_with(suffix));
    let Some(suffix) = suffix else {
        return Some(original);
    };
    let base = item.strip_suffix(suffix)?;
    if suffix == "_hanging_sign" {
        if face == D::Up {
            return None;
        }
    } else if face == D::Down {
        return None;
    }
    let selected = if face.is_horizontal() {
        Block::from_registry_key(&format!("{base}_wall{suffix}"))
    } else {
        Block::from_registry_key(item)
    }?;
    (selected.item_id == original.item_id).then_some(selected)
}

pub(super) fn nearest(look: D, yaw: f32, pitch: f32) -> D {
    let (x, z) = yaw.to_radians().sin_cos();
    let (y, horizontal) = pitch.to_radians().sin_cos();
    if y.abs() > horizontal.abs() * x.abs().max(z.abs()) {
        if y > 0. { D::Down } else { D::Up }
    } else {
        look
    }
}

pub(super) fn full(id: u16) -> bool {
    collision_shapes(id).is_some_and(|shapes| {
        shapes
            .iter()
            .any(|s| s.min == [0., 0., 0.] && s.max == [1., 1., 1.])
    })
}

pub(super) async fn hinge(
    w: &World,
    b: &Block,
    pos: BlockPos,
    look: D,
    x: f32,
    z: f32,
) -> &'static str {
    let right = look.rotate_clockwise();
    let mut bias = 0;
    let mut pair = 0;
    for (side, sign) in [(right, 1), (right.opposite(), -1)] {
        let at = pos.offset(side.to_offset());
        if let Some(id) = loaded_state(w, at).await {
            if full(id) {
                bias += sign;
            }
            if Block::from_state_id(id).is_some_and(|other| other.id == b.id)
                && prop(b, id, "half") == "lower"
            {
                pair += sign;
            }
        }
        if loaded_state(w, at.up()).await.is_some_and(full) {
            bias += sign;
        }
    }
    // A matching lower door takes priority over adjacent wall density.
    let click_right = match look {
        D::North => x > 0.5,
        D::South => x < 0.5,
        D::West => z < 0.5,
        D::East => z > 0.5,
        _ => false,
    };
    if pair < 0 || (pair == 0 && (bias > 0 || (bias == 0 && click_right))) {
        "right"
    } else {
        "left"
    }
}

async fn stair_at(w: &World, pos: BlockPos, half: &str) -> Option<D> {
    let id = loaded_state(w, pos).await?;
    let b = Block::from_state_id(id)?;
    if !b.name.ends_with("_stairs") || prop(&b, id, "half") != half {
        return None;
    }
    Some(dir(&prop(&b, id, "facing")))
}

async fn stair_shape(w: &World, pos: BlockPos, look: D, half: &str) -> &'static str {
    for (side, outer) in [(look, true), (look.opposite(), false)] {
        let Some(turn) = stair_at(w, pos.offset(side.to_offset()), half).await else {
            continue;
        };
        if turn == look || turn == look.opposite() {
            continue;
        }
        let check = if outer { turn.opposite() } else { turn };
        if stair_at(w, pos.offset(check.to_offset()), half).await == Some(look) {
            continue;
        }
        return match (outer, turn == look.rotate_clockwise()) {
            (true, true) => "outer_right",
            (true, false) => "outer_left",
            (false, true) => "inner_right",
            (false, false) => "inner_left",
        };
    }
    "straight"
}

async fn rail(w: &World, pos: BlockPos) -> bool {
    loaded_state(w, pos)
        .await
        .and_then(Block::from_state_id)
        .is_some_and(|b| b.name.ends_with("rail"))
}

async fn rail_shape(w: &World, pos: BlockPos, curves: bool, initial: &str) -> &'static str {
    let mut links = 0u8;
    let mut higher = 0u8;
    for (side, bit) in [(D::North, 1), (D::South, 2), (D::West, 4), (D::East, 8)] {
        let at = pos.offset(side.to_offset());
        if rail(w, at).await {
            links |= bit;
        } else if rail(w, at.up()).await {
            links |= bit;
            higher |= bit;
        } else if rail(w, at.down()).await {
            links |= bit;
        }
    }
    if curves {
        if links.count_ones() >= 3 {
            let powered =
                crate::block::blocks::redstone::block_receives_redstone_power(w, &pos).await;
            let corners = [
                (5, "north_west"),
                (9, "north_east"),
                (6, "south_west"),
                (10, "south_east"),
            ];
            for i in 0..4 {
                let (mask, shape) = corners[if powered { i } else { 3 - i }];
                if links & mask == mask {
                    return shape;
                }
            }
        }
        match links {
            5 => return "north_west",
            9 => return "north_east",
            6 => return "south_west",
            10 => return "south_east",
            _ => {}
        }
    }
    let ew = match links {
        1..=3 => false,
        4 | 8 | 12 => true,
        _ => matches!(initial, "east_west" | "ascending_west" | "ascending_east"),
    };
    match (ew, higher) {
        (true, h) if h & 8 != 0 => "ascending_east",
        (true, h) if h & 4 != 0 => "ascending_west",
        (false, h) if h & 1 != 0 => "ascending_north",
        (false, h) if h & 2 != 0 => "ascending_south",
        (true, _) => "east_west",
        _ => "north_south",
    }
}

fn pane(n: &str) -> bool {
    n == "iron_bars" || n.ends_with("glass_pane")
}

// The face towards the connecting piece must cover its entire side. Exceptions
// such as leaves have a collision box but do not take a connection.
pub(crate) fn sturdy_neighbor(b: &Block, id: u16, side: D) -> bool {
    if b.name.ends_with("_leaves")
        || matches!(
            b.name,
            "barrier" | "carved_pumpkin" | "jack_o_lantern" | "pumpkin" | "melon" | "shulker_box"
        )
        || b.name.ends_with("_shulker_box")
    {
        return false;
    }
    use pumpkin_world::block::registry::{
        LIGHT_FACE_NEG_X, LIGHT_FACE_NEG_Z, LIGHT_FACE_POS_X, LIGHT_FACE_POS_Z, support_faces,
    };
    let face = match side {
        D::East => LIGHT_FACE_NEG_X,
        D::West => LIGHT_FACE_POS_X,
        D::North => LIGHT_FACE_POS_Z,
        D::South => LIGHT_FACE_NEG_Z,
        _ => return false,
    };
    support_faces(id) & face != 0
}

async fn wall_or_pane(w: &World, b: &Block, id: u16, pos: BlockPos) -> u16 {
    let wall = b.name.ends_with("_wall");
    let mut sides = ["none"; 4];
    let mut mask = 0u8;
    let mut tall = 0u8;
    let mut post_above = false;
    let mut center_covered = false;
    if wall && let Some(above) = loaded_state(w, pos.up()).await {
        if let Some(other) = Block::from_state_id(above) {
            post_above = other.name.ends_with("_wall") && prop(&other, above, "up") == "true";
        }
        if let Some(shapes) = collision_shapes(above) {
            for shape in shapes.iter().filter(|s| s.min[1] <= 0.) {
                let covers = |x0: f64, z0: f64, x1: f64, z1: f64| {
                    shape.min[0] <= x0 / 16.
                        && shape.max[0] >= x1 / 16.
                        && shape.min[2] <= z0 / 16.
                        && shape.max[2] >= z1 / 16.
                };
                center_covered |= covers(7., 7., 9., 9.);
                if covers(7., 0., 9., 9.) {
                    tall |= 1
                }
                if covers(7., 7., 9., 16.) {
                    tall |= 2
                }
                if covers(0., 7., 9., 9.) {
                    tall |= 4
                }
                if covers(7., 7., 16., 9.) {
                    tall |= 8
                }
            }
        }
    }
    for (i, d) in [D::North, D::South, D::West, D::East]
        .into_iter()
        .enumerate()
    {
        let Some(other_id) = loaded_state(w, pos.offset(d.to_offset())).await else {
            // Keep an unavailable edge intact without suppressing updates on the other sides.
            let value = prop(b, id, ["north", "south", "west", "east"][i]);
            sides[i] = match value {
                "true" => "true",
                "false" => "false",
                "low" => "low",
                "tall" => "tall",
                _ => "none",
            };
            if matches!(sides[i], "true" | "low" | "tall") {
                mask |= 1 << i;
            }
            if sides[i] == "tall" {
                tall |= 1 << i;
            }
            continue;
        };
        let Some(other) = Block::from_state_id(other_id) else {
            return id;
        };
        let join = other.name.ends_with("_wall")
            || (!wall && pane(other.name))
            || (wall
                && (other.name == "iron_bars"
                    || (other.name.ends_with("_fence_gate")
                        && dir(&prop(&other, other_id, "facing")).to_axis() != d.to_axis())))
            || sturdy_neighbor(&other, other_id, d);
        if join {
            mask |= 1 << i;
        }
        sides[i] = if !wall {
            if join { "true" } else { "false" }
        } else if !join {
            "none"
        } else if tall & (1 << i) != 0 {
            "tall"
        } else {
            "low"
        };
    }
    let up = post_above || !matches!(mask, 3 | 12) || (center_covered && tall & mask != mask);
    state(
        b,
        id,
        &[
            ("north", sides[0]),
            ("south", sides[1]),
            ("west", sides[2]),
            ("east", sides[3]),
            ("up", if up { "true" } else { "false" }),
        ],
    )
}

pub(crate) async fn connected(w: &World, b: &Block, id: u16, pos: BlockPos) -> u16 {
    if pane(b.name) || b.name.ends_with("_wall") {
        return wall_or_pane(w, b, id, pos).await;
    }
    if b.name.ends_with("_fence_gate") {
        let side = dir(&prop(b, id, "facing")).rotate_clockwise();
        for d in [side, side.opposite()] {
            if loaded_state(w, pos.offset(d.to_offset()))
                .await
                .and_then(Block::from_state_id)
                .is_some_and(|other| other.name.ends_with("_wall"))
            {
                return state(b, id, &[("in_wall", "true")]);
            }
        }
        return state(b, id, &[("in_wall", "false")]);
    }
    if b.name.ends_with("_stairs") {
        let look = dir(&prop(b, id, "facing"));
        let shape = stair_shape(w, pos, look, &prop(b, id, "half")).await;
        return state(b, id, &[("shape", shape)]);
    }
    if b.name.ends_with("rail") {
        let shape = rail_shape(w, pos, b.name == "rail", &prop(b, id, "shape")).await;
        return state(b, id, &[("shape", shape)]);
    }
    id
}
