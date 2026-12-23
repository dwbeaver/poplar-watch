pub const GRID: f32 = 24.0;

pub const STROKE: f32 = 1.6;

pub type Point = (f32, f32);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mark {
    Arc {
        centre: Point,
        radius: f32,
        start: f32,
        sweep: f32,
    },
    Line(Point, Point),
    Polyline(&'static [Point]),
    Polygon(&'static [Point]),
    Circle {
        centre: Point,
        radius: f32,
    },
    Bezier([Point; 4]),
    Dot {
        centre: Point,
        radius: f32,
    },
}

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

pub const LAYERS: &[Mark] = &[
    Mark::Polygon(&[(12.0, 4.0), (20.5, 8.0), (12.0, 12.0), (3.5, 8.0)]),
    Mark::Polyline(&[(3.5, 12.0), (12.0, 16.0), (20.5, 12.0)]),
    Mark::Polyline(&[(3.5, 16.0), (12.0, 20.0), (20.5, 16.0)]),
];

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
