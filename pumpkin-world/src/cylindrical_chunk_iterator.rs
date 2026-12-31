use std::num::NonZeroU8;

use pumpkin_util::math::vector2::Vector2;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cylindrical {
    pub center: Vector2<i32>,
    pub view_distance: NonZeroU8,
}

impl Cylindrical {
    pub fn new(center: Vector2<i32>, view_distance: NonZeroU8) -> Self {
        Self {
            center,
            view_distance,
        }
    }

    pub fn for_each_changed_chunk(
        old_cylindrical: Cylindrical,
        new_cylindrical: Cylindrical,
        mut newly_included: impl FnMut(Vector2<i32>),
        mut just_removed: impl FnMut(Vector2<i32>),
    ) {
        for x in new_cylindrical.left()..=new_cylindrical.right() {
            for z in new_cylindrical.bottom()..=new_cylindrical.top() {
                if new_cylindrical.is_within_distance(x, z)
                    && !old_cylindrical.is_within_distance(x, z)
                {
                    newly_included(Vector2::new(x, z));
                }
            }
        }

        for x in old_cylindrical.left()..=old_cylindrical.right() {
            for z in old_cylindrical.bottom()..=old_cylindrical.top() {
                if old_cylindrical.is_within_distance(x, z)
                    && !new_cylindrical.is_within_distance(x, z)
                {
                    just_removed(Vector2::new(x, z));
                }
            }
        }
    }

    fn left(&self) -> i32 {
        self.center.x - self.view_distance.get() as i32 - 1
    }

    fn bottom(&self) -> i32 {
        self.center.z - self.view_distance.get() as i32 - 1
    }

    fn right(&self) -> i32 {
        self.center.x + self.view_distance.get() as i32 + 1
    }

    fn top(&self) -> i32 {
        self.center.z + self.view_distance.get() as i32 + 1
    }

    pub fn is_within_distance(&self, x: i32, z: i32) -> bool {
        let rel_x = ((x - self.center.x).abs() - 1).max(0);
        let rel_z = ((z - self.center.z).abs() - 1).max(0);

        let max_leg = (rel_x.max(rel_z) - 1).max(0) as i64;
        let min_leg = rel_x.min(rel_z) as i64;

        let hyp_sqr = max_leg * max_leg + min_leg * min_leg;
        hyp_sqr < (i64::from(self.view_distance.get()).pow(2))
    }

    /// Returns all chunks within this cylinder
    pub fn all_chunks_within(&self) -> Vec<Vector2<i32>> {
        let side = (usize::from(self.view_distance.get()) + 1) * 2 + 1;
        let mut all_chunks = Vec::with_capacity(side * side);
        for x in self.left()..=self.right() {
            for z in self.bottom()..=self.top() {
                if self.is_within_distance(x, z) {
                    all_chunks.push(Vector2::new(x, z));
                }
            }
        }
        all_chunks
    }
}

#[cfg(test)]
mod test {

    use std::num::NonZeroU8;

    use super::Cylindrical;
    use pumpkin_util::math::vector2::Vector2;

    #[test]
    fn test_bounds() {
        let cylinder = Cylindrical::new(Vector2::new(0, 0), unsafe { NonZeroU8::new_unchecked(1) });
        for chunk in cylinder.all_chunks_within() {
            assert!(chunk.x >= cylinder.left() && chunk.x <= cylinder.right());
            assert!(chunk.z >= cylinder.bottom() && chunk.z <= cylinder.top());
        }

        for x in (cylinder.left() - 2)..=(cylinder.right() + 2) {
            for z in (cylinder.bottom() - 2)..=(cylinder.top() + 2) {
                if cylinder.is_within_distance(x, z) {
                    assert!(x >= cylinder.left() && x <= cylinder.right());
                    assert!(z >= cylinder.bottom() && z <= cylinder.top());
                }
            }
        }
    }
}
