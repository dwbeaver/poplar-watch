//! The section icons as stroke geometry on a 24-unit grid, drawn with round caps and joins
//! and scaled to the icon box.

/// Side of the grid the icons are defined on.
pub const GRID: f32 = 24.0;

/// Stroke width, in grid units.
pub const STROKE: f32 = 1.6;

/// A point on the grid, x right and y down.
pub type Point = (f32, f32);

/// One stroked or filled mark of an icon.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mark {
    /// Part of a circle, from `start` degrees through `sweep` degrees, both clockwise from
    /// the positive x axis.
    Arc {
        centre: Point,
        radius: f32,
        start: f32,
        sweep: f32,
    },
    Line(Point, Point),
    /// Connected segments, left open.
    Polyline(&'static [Point]),
    /// Connected segments, closed back to the first point.
    Polygon(&'static [Point]),
    Circle {
        centre: Point,
        radius: f32,
    },
    /// A cubic Bézier curve: start, two control points, end.
    Bezier([Point; 4]),
    /// A filled disc.
    Dot {
        centre: Point,
        radius: f32,
    },
}

/// CPU: a gauge, the upper half of a dial with a needle.
pub const GAUGE: &[Mark] = &[
    Mark::Arc {
        centre: (12.0, 17.0),
        radius: 8.0,
        start: 180.0,
        sweep: 180.0,
    },
    Mark::Line((12.0, 17.0), (16.5, 11.0)),
    Mark::Dot {
        centre: (12.0, 17.0),
        radius: 1.6,
    },
];

/// RAM: three stacked layers.
pub const LAYERS: &[Mark] = &[
    Mark::Polygon(&[(12.0, 4.0), (20.5, 8.0), (12.0, 12.0), (3.5, 8.0)]),
    Mark::Polyline(&[(3.5, 12.0), (12.0, 16.0), (20.5, 12.0)]),
    Mark::Polyline(&[(3.5, 16.0), (12.0, 20.0), (20.5, 16.0)]),
];

/// NET: a globe with its equator and two meridians.
pub const GLOBE: &[Mark] = &[
    Mark::Circle {
        centre: (12.0, 12.0),
        radius: 9.0,
    },
    Mark::Line((3.0, 12.0), (21.0, 12.0)),
    Mark::Bezier([(12.0, 3.0), (15.2, 6.0), (15.2, 18.0), (12.0, 21.0)]),
    Mark::Bezier([(12.0, 3.0), (8.8, 6.0), (8.8, 18.0), (12.0, 21.0)]),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Every point that bounds a mark: path points, Bézier control points (the curve stays
    /// inside their hull), the extreme points of circles, and points every degree along arcs.
    fn bounding_points(mark: Mark) -> Vec<Point> {
        let round = |(x, y): Point, r: f32| vec![(x - r, y - r), (x + r, y + r)];

        match mark {
            Mark::Arc {
                centre: (x, y),
                radius,
                start,
                sweep,
            } => (0..=360_u16)
                .map(f32::from)
                .filter(|&step| step <= sweep.abs())
                .map(|step| {
                    let (sin, cos) = (start + step * sweep.signum()).to_radians().sin_cos();
                    (x + radius * cos, y + radius * sin)
                })
                .collect(),
            Mark::Circle { centre, radius } | Mark::Dot { centre, radius } => round(centre, radius),
            Mark::Line(a, b) => vec![a, b],
            Mark::Polyline(points) | Mark::Polygon(points) => points.to_vec(),
            Mark::Bezier(points) => points.to_vec(),
        }
    }

    #[test]
    fn every_icon_fits_its_box_with_room_for_the_stroke() {
        let margin = STROKE / 2.0;

        for icon in [GAUGE, LAYERS, GLOBE] {
            for &mark in icon {
                for (x, y) in bounding_points(mark) {
                    assert!(
                        (margin..=GRID - margin).contains(&x)
                            && (margin..=GRID - margin).contains(&y),
                        "{mark:?} reaches ({x}, {y})"
                    );
                }
            }
        }
    }

    #[test]
    fn the_gauge_needle_stays_inside_the_dial() {
        let [Mark::Arc { radius, .. }, Mark::Line((x0, y0), (x1, y1)), ..] = GAUGE else {
            return;
        };

        assert!((x1 - x0).hypot(y1 - y0) < *radius);
        assert!(y1 < y0, "the needle points up into the dial");
    }

    /// The edge of a layer running from its left corner down to its bottom point.
    fn lower_left_edge(mark: Mark) -> Option<(Point, Point)> {
        match mark {
            Mark::Polygon(&[_, _, bottom, left]) | Mark::Polyline(&[left, bottom, _]) => {
                Some((left, bottom))
            }
            Mark::Arc { .. }
            | Mark::Line(..)
            | Mark::Polyline(_)
            | Mark::Polygon(_)
            | Mark::Circle { .. }
            | Mark::Bezier(_)
            | Mark::Dot { .. } => None,
        }
    }

    #[test]
    fn the_layers_leave_a_gap_at_least_a_stroke_wide() {
        let edges: Vec<(Point, Point)> =
            LAYERS.iter().filter_map(|&m| lower_left_edge(m)).collect();

        assert_eq!(edges.len(), 3);

        for pair in edges.windows(2) {
            let ((ax, ay), (bx, by)) = pair[0];
            let ((cx, cy), _) = pair[1];

            // Distance from the next layer's left corner to this layer's edge line.
            let distance =
                ((bx - ax) * (ay - cy) - (ax - cx) * (by - ay)).abs() / (bx - ax).hypot(by - ay);

            assert!(
                distance - STROKE >= STROKE,
                "strokes {distance} apart leave a gap of {}",
                distance - STROKE
            );
        }
    }
}
