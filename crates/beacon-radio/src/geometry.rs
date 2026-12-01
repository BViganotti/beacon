//! Two-dimensional geometry used by radio propagation.

/// A point or vector in the simulation plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec2 {
    /// Horizontal coordinate in metres.
    pub x: f64,
    /// Vertical coordinate in metres.
    pub y: f64,
}

impl Vec2 {
    /// Construct a vector.
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    /// Both coordinates are finite.
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }

    /// Squared Euclidean distance.
    pub fn distance_sq(self, other: Self) -> f64 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        dx * dx + dy * dy
    }

    /// Euclidean distance.
    pub fn distance(self, other: Self) -> f64 {
        self.distance_sq(other).sqrt()
    }

    /// Squared length.
    pub fn length_sq(self) -> f64 {
        self.x * self.x + self.y * self.y
    }

    /// Euclidean length.
    pub fn length(self) -> f64 {
        self.length_sq().sqrt()
    }

    /// Dot product.
    pub fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y
    }

    /// Component-wise sum.
    pub fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }

    /// Component-wise difference.
    pub fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }

    /// Uniform scale.
    pub fn scale(self, factor: f64) -> Self {
        Self::new(self.x * factor, self.y * factor)
    }

    /// Linear interpolation between this point and `other`.
    pub fn lerp(self, other: Self, t: f64) -> Self {
        Self::new(
            self.x + (other.x - self.x) * t,
            self.y + (other.y - self.y) * t,
        )
    }

    /// The point halfway between two positions.
    pub fn midpoint(self, other: Self) -> Self {
        self.lerp(other, 0.5)
    }

    /// Unit vector, or `None` for a zero-length vector.
    pub fn normalize(self) -> Option<Self> {
        let length = self.length();
        if length <= f64::EPSILON || !length.is_finite() {
            None
        } else {
            Some(self.scale(1.0 / length))
        }
    }
}

/// Whether the closed segment `a`-`b` touches the axis-aligned rectangle.
pub fn segment_rect_intersects(a: Vec2, b: Vec2, min: Vec2, max: Vec2) -> bool {
    if !(a.is_finite() && b.is_finite() && min.is_finite() && max.is_finite()) {
        return false;
    }
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let mut t0 = 0.0f64;
    let mut t1 = 1.0f64;
    let checks = [
        (-dx, a.x - min.x),
        (dx, max.x - a.x),
        (-dy, a.y - min.y),
        (dy, max.y - a.y),
    ];
    for (p, q) in checks {
        if p == 0.0 {
            if q < 0.0 {
                return false;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                if r > t1 {
                    return false;
                }
                if r > t0 {
                    t0 = r;
                }
            } else {
                if r < t0 {
                    return false;
                }
                if r < t1 {
                    t1 = r;
                }
            }
        }
    }
    true
}

/// Whether the closed segment `a`-`b` touches the circle.
pub fn segment_circle_intersects(a: Vec2, b: Vec2, center: Vec2, radius: f64) -> bool {
    if !(a.is_finite() && b.is_finite() && center.is_finite())
        || !radius.is_finite()
        || radius <= 0.0
    {
        return false;
    }
    let ab = b.sub(a);
    let ac = center.sub(a);
    let length_sq = ab.length_sq();
    let t = if length_sq <= f64::EPSILON {
        0.0
    } else {
        (ac.dot(ab) / length_sq).clamp(0.0, 1.0)
    };
    a.add(ab.scale(t)).distance_sq(center) <= radius * radius
}

/// Closest point on the segment to `point`.
pub fn closest_point_on_segment(a: Vec2, b: Vec2, point: Vec2) -> Vec2 {
    let ab = b.sub(a);
    let length_sq = ab.length_sq();
    if length_sq <= f64::EPSILON {
        return a;
    }
    let t = (point.sub(a).dot(ab) / length_sq).clamp(0.0, 1.0);
    a.add(ab.scale(t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vector_arithmetic() {
        let a = Vec2::new(3.0, 4.0);
        assert_eq!(a.length(), 5.0);
        assert_eq!(a.length_sq(), 25.0);
        assert_eq!(a.add(Vec2::new(1.0, 1.0)), Vec2::new(4.0, 5.0));
        assert_eq!(a.sub(Vec2::new(3.0, 2.0)), Vec2::new(0.0, 2.0));
        assert_eq!(a.scale(2.0), Vec2::new(6.0, 8.0));
        assert_eq!(a.dot(Vec2::new(2.0, 0.0)), 6.0);
        assert_eq!(a.distance(Vec2::new(0.0, 0.0)), 5.0);
        assert_eq!(a.midpoint(Vec2::new(5.0, 8.0)), Vec2::new(4.0, 6.0));
        assert!(a.is_finite());
        assert!(!Vec2::new(f64::NAN, 0.0).is_finite());
    }

    #[test]
    fn normalization_rejects_zero_length() {
        let unit = Vec2::new(0.0, 7.0).normalize().unwrap();
        assert!((unit.y - 1.0).abs() < 1e-12);
        assert_eq!(Vec2::new(0.0, 0.0).normalize(), None);
        assert_eq!(Vec2::new(f64::INFINITY, 0.0).normalize(), None);
    }

    #[test]
    fn rectangle_crossing_cases() {
        let min = Vec2::new(0.0, 0.0);
        let max = Vec2::new(10.0, 10.0);
        assert!(segment_rect_intersects(
            Vec2::new(-5.0, 5.0),
            Vec2::new(15.0, 5.0),
            min,
            max
        ));
        assert!(segment_rect_intersects(
            Vec2::new(-5.0, -5.0),
            Vec2::new(5.0, 5.0),
            min,
            max
        ));
        assert!(segment_rect_intersects(
            Vec2::new(2.0, 2.0),
            Vec2::new(3.0, 3.0),
            min,
            max
        ));
        assert!(segment_rect_intersects(
            Vec2::new(-5.0, 0.0),
            Vec2::new(0.0, 0.0),
            min,
            max
        ));
        assert!(!segment_rect_intersects(
            Vec2::new(-5.0, -1.0),
            Vec2::new(15.0, -1.0),
            min,
            max
        ));
        assert!(!segment_rect_intersects(
            Vec2::new(11.0, 0.0),
            Vec2::new(20.0, 10.0),
            min,
            max
        ));
    }

    #[test]
    fn degenerate_segments_are_safe() {
        let min = Vec2::new(0.0, 0.0);
        let max = Vec2::new(10.0, 10.0);
        assert!(segment_rect_intersects(
            Vec2::new(5.0, 5.0),
            Vec2::new(5.0, 5.0),
            min,
            max
        ));
        assert!(!segment_rect_intersects(
            Vec2::new(20.0, 20.0),
            Vec2::new(20.0, 20.0),
            min,
            max
        ));
    }

    #[test]
    fn circle_crossing_cases() {
        let center = Vec2::new(0.0, 0.0);
        assert!(segment_circle_intersects(
            Vec2::new(-10.0, 0.0),
            Vec2::new(10.0, 0.0),
            center,
            2.0
        ));
        assert!(segment_circle_intersects(
            Vec2::new(1.0, 0.0),
            Vec2::new(1.0, 1.0),
            center,
            2.0
        ));
        assert!(!segment_circle_intersects(
            Vec2::new(3.0, 3.0),
            Vec2::new(4.0, 4.0),
            center,
            2.0
        ));
        assert!(segment_circle_intersects(
            Vec2::new(2.0, 0.0),
            Vec2::new(2.0, 0.0),
            center,
            2.0
        ));
        assert!(!segment_circle_intersects(
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 1.0),
            center,
            -1.0
        ));
    }

    #[test]
    fn closest_point_is_clamped() {
        let a = Vec2::new(0.0, 0.0);
        let b = Vec2::new(10.0, 0.0);
        assert_eq!(
            closest_point_on_segment(a, b, Vec2::new(5.0, 9.0)),
            Vec2::new(5.0, 0.0)
        );
        assert_eq!(
            closest_point_on_segment(a, b, Vec2::new(-3.0, 9.0)),
            Vec2::new(0.0, 0.0)
        );
        assert_eq!(closest_point_on_segment(a, a, Vec2::new(4.0, 4.0)), a);
    }
}
