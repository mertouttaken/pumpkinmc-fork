use proc_macro2::TokenStream;
use quote::{ToTokens, quote};
use serde::Deserialize;

use super::int_provider::IntProvider;

#[derive(Deserialize, Clone, Debug)]
pub struct Experience {
    pub experience: IntProvider,
}

impl ToTokens for Experience {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let experience = self.experience.to_token_stream();

        tokens.extend(quote! {
            Experience { experience: #experience }
        });
    }
}

/// Get the number of points in a level.
pub fn points_in_level(level: i32) -> i32 {
    match level.max(0) {
        0..=15 => 2 * level.max(0) + 7,
        16..=30 => 5 * level - 38,
        _ => level.saturating_mul(9) - 158,
    }
}

fn total(level: i32) -> i64 {
    let n = i64::from(level.clamp(0, 30000));
    match n {
        0..=15 => n * n + 6 * n,
        16..=30 => (5 * n * n - 81 * n + 720) / 2,
        _ => (9 * n * n - 325 * n + 4440) / 2,
    }
}

pub fn points_to_level(level: i32) -> i32 {
    total(level).min(i64::from(i32::MAX)) as i32
}

pub fn total_to_level_and_points(total_points: i32) -> (i32, i32) {
    let points = i64::from(total_points.max(0));
    // At level 30,000 the cumulative cost exceeds the signed XP field.
    let (mut low, mut high) = (0, 30000);
    while low + 1 < high {
        let mid = (low + high) / 2;
        if total(mid) <= points {
            low = mid;
        } else {
            high = mid;
        }
    }
    (low, (points - total(low)) as i32)
}

#[test]
fn xp_boundaries_round_trip() {
    assert_eq!(total_to_level_and_points(-100), (0, 0));
    for level in 0..=21862 {
        let start = points_to_level(level);
        assert_eq!(total_to_level_and_points(start), (level, 0));
        assert_eq!(points_to_level(level + 1) - start, points_in_level(level));
    }
    let (level, rest) = total_to_level_and_points(i32::MAX);
    assert_eq!(points_to_level(level) + rest, i32::MAX);
}

/// Calculate progress (0.0 to 1.0) from points within a level.
pub fn progress_in_level(points: i32, level: i32) -> f32 {
    let max_points = points_in_level(level);

    let progress = (points as f32) / (max_points as f32);
    progress.clamp(0.0, 1.0)
}
