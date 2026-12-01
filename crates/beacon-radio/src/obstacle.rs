//! Obstacles that attenuate radio links.

use super::geometry::{segment_circle_intersects, segment_rect_intersects, Vec2};
use beacon_core::limits::MAX_OBSTACLES;

/// Supported obstacle shapes. Rectangles are axis aligned with `x`/`y` at the
/// top-left corner; circles use centre coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ObstacleShape {
    /// Axis-aligned rectangle.
    Rect {
        /// Left edge.
        x: f64,
        /// Top edge.
        y: f64,
        /// Positive width.
        w: f64,
        /// Positive height.
        h: f64,
    },
    /// Circle.
    Circle {
        /// Centre x.
        x: f64,
        /// Centre y.
        y: f64,
        /// Positive radius.
        r: f64,
    },
}

impl ObstacleShape {
    /// Validate geometry finiteness and positivity.
    pub fn validate(&self) -> Result<(), ObstacleError> {
        match *self {
            ObstacleShape::Rect { x, y, w, h } => {
                if !(x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite()) {
                    return Err(ObstacleError::NonFinite);
                }
                if w <= 0.0 || h <= 0.0 {
                    return Err(ObstacleError::Degenerate);
                }
                Ok(())
            }
            ObstacleShape::Circle { x, y, r } => {
                if !(x.is_finite() && y.is_finite() && r.is_finite()) {
                    return Err(ObstacleError::NonFinite);
                }
                if r <= 0.0 {
                    return Err(ObstacleError::Degenerate);
                }
                Ok(())
            }
        }
    }

    /// Whether the segment between two positions crosses the shape.
    pub fn blocks(&self, a: Vec2, b: Vec2) -> bool {
        match *self {
            ObstacleShape::Rect { x, y, w, h } => segment_rect_intersects(
                a,
                b,
                Vec2::new(x, y),
                Vec2::new(x + w, y + h),
            ),
            ObstacleShape::Circle { x, y, r } => {
                segment_circle_intersects(a, b, Vec2::new(x, y), r)
            }
        }
    }

    /// Stable lower-case kind name.
    pub fn kind(&self) -> &'static str {
        match self {
            ObstacleShape::Rect { .. } => "rect",
            ObstacleShape::Circle { .. } => "circle",
        }
    }
}

/// One obstacle with a fixed attenuation in decibels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Obstacle {
    /// Stable obstacle identifier.
    pub id: u32,
    /// Geometry.
    pub shape: ObstacleShape,
    /// Additional path loss when the segment crosses the shape.
    pub attenuation_db: f64,
}

impl Obstacle {
    /// Construct an obstacle.
    pub fn new(id: u32, shape: ObstacleShape, attenuation_db: f64) -> Self {
        Self {
            id,
            shape,
            attenuation_db,
        }
    }

    /// Validate shape and attenuation.
    pub fn validate(&self) -> Result<(), ObstacleError> {
        self.shape.validate()?;
        if !self.attenuation_db.is_finite() {
            return Err(ObstacleError::NonFinite);
        }
        if !(0.0..=200.0).contains(&self.attenuation_db) {
            return Err(ObstacleError::AttenuationRange);
        }
        Ok(())
    }

    /// Attenuation contributed by this obstacle for a link, if it blocks it.
    pub fn loss_db(&self, a: Vec2, b: Vec2) -> f64 {
        if self.shape.blocks(a, b) {
            self.attenuation_db
        } else {
            0.0
        }
    }
}

/// Obstacle validation error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObstacleError {
    /// Non-finite numbers in the shape or attenuation.
    NonFinite,
    /// Zero or negative size.
    Degenerate,
    /// Attenuation outside the supported range.
    AttenuationRange,
    /// More obstacles than the scenario limit.
    TooMany,
}

impl std::fmt::Display for ObstacleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ObstacleError::NonFinite => f.write_str("obstacle has non-finite values"),
            ObstacleError::Degenerate => f.write_str("obstacle has non-positive size"),
            ObstacleError::AttenuationRange => {
                f.write_str("obstacle attenuation must be between 0 and 200 dB")
            }
            ObstacleError::TooMany => f.write_str("too many obstacles"),
        }
    }
}

impl std::error::Error for ObstacleError {}

/// Validate a whole obstacle list, including the count limit.
pub fn validate_obstacles(obstacles: &[Obstacle]) -> Result<(), ObstacleError> {
    if obstacles.len() > MAX_OBSTACLES {
        return Err(ObstacleError::TooMany);
    }
    for obstacle in obstacles {
        obstacle.validate()?;
    }
    Ok(())
}

/// Total obstacle loss along a segment.
pub fn obstacle_loss_db(obstacles: &[Obstacle], a: Vec2, b: Vec2) -> f64 {
    let mut loss = 0.0;
    for obstacle in obstacles {
        loss += obstacle.loss_db(a, b);
    }
    loss.min(200.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wall() -> Obstacle {
        Obstacle::new(
            1,
            ObstacleShape::Rect {
                x: 40.0,
                y: 0.0,
                w: 10.0,
                h: 100.0,
            },
            12.0,
        )
    }

    fn blob() -> Obstacle {
        Obstacle::new(
            2,
            ObstacleShape::Circle {
                x: 100.0,
                y: 100.0,
                r: 25.0,
            },
            9.5,
        )
    }

    #[test]
    fn obstacles_validate() {
        assert!(wall().validate().is_ok());
        assert!(blob().validate().is_ok());
        let bad = Obstacle::new(
            3,
            ObstacleShape::Rect {
                x: 0.0,
                y: 0.0,
                w: 0.0,
                h: 10.0,
            },
            5.0,
        );
        assert_eq!(bad.validate(), Err(ObstacleError::Degenerate));
        let nan = Obstacle::new(
            4,
            ObstacleShape::Circle {
                x: f64::NAN,
                y: 0.0,
                r: 1.0,
            },
            5.0,
        );
        assert_eq!(nan.validate(), Err(ObstacleError::NonFinite));
        let loud = Obstacle::new(5, blob().shape, 500.0);
        assert_eq!(loud.validate(), Err(ObstacleError::AttenuationRange));
        assert_eq!(wall().shape.kind(), "rect");
        assert_eq!(blob().shape.kind(), "circle");
    }

    #[test]
    fn segment_loss_follows_crossings() {
        let obstacle = wall();
        let crossing = obstacle.loss_db(Vec2::new(0.0, 50.0), Vec2::new(100.0, 50.0));
        let clear = obstacle.loss_db(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0));
        assert_eq!(crossing, 12.0);
        assert_eq!(clear, 0.0);
    }

    #[test]
    fn multiple_obstacles_accumulate_and_cap() {
        let obstacles = vec![
            wall(),
            blob(),
            Obstacle::new(
                3,
                ObstacleShape::Rect {
                    x: 200.0,
                    y: 0.0,
                    w: 10.0,
                    h: 100.0,
                },
                50.0,
            ),
        ];
        let loss = obstacle_loss_db(&obstacles, Vec2::new(0.0, 50.0), Vec2::new(300.0, 50.0));
        assert!((loss - 62.0).abs() < 1e-9);
        let capped = obstacle_loss_db(&obstacles, Vec2::new(0.0, 100.0), Vec2::new(300.0, 100.0));
        assert!((capped - 71.5).abs() < 1e-9);
    }

    #[test]
    fn validation_limits_count() {
        let many = vec![wall(); MAX_OBSTACLES + 1];
        assert_eq!(validate_obstacles(&many), Err(ObstacleError::TooMany));
        assert!(validate_obstacles(&many[..2]).is_ok());
    }

    #[test]
    fn errors_display() {
        assert!(ObstacleError::NonFinite.to_string().contains("finite"));
        assert!(ObstacleError::TooMany.to_string().contains("many"));
    }
}
