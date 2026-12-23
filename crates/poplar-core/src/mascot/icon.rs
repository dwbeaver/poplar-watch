use super::sprites::baked;
use super::state::Pose;
use crate::raster::{dim_f32, unit_to_byte, Mask, Region};
use crate::theme::{outline_disk, unpremultiply, Theme};

const SIDE_AT_100: f32 = 16.0;

const CROP_SIDE: f32 = 120.0;

const CONTRAST: f32 = 1.6;
const MIDPOINT: f32 = 128.0;

fn crop_corner(pose: Pose) -> (f32, f32) {
    match pose {
        Pose::Eating(..) | Pose::Gulp | Pose::Lift => (52.0, 24.0),
        Pose::Reach => (47.0, 24.0),
        Pose::Drowsy => (52.0, 29.5),
        Pose::Lying => (36.0, 30.0),
        Pose::Asleep | Pose::AsleepInhale => (18.0, 45.0),
    }
}

fn sharpened(mut mask: Mask) -> Mask {
    for value in mask.pixels_mut() {
        let steep = (f32::from(*value) - MIDPOINT) * CONTRAST + MIDPOINT;
        *value = unit_to_byte(steep / 255.0);
    }

    mask
}

#[must_use]
pub fn paint(pose: Pose, side: usize) -> Vec<u32> {
    let corner = crop_corner(pose);
    let factor = dim_f32(side) / CROP_SIDE;

    let (art, silhouette) = baked(pose);
    let mut art = art.cropped(corner, factor, side);
    let mut silhouette = silhouette.cropped(corner, factor, side);

    if dim_f32(side) <= SIDE_AT_100 {
        art = sharpened(art);
        silhouette = sharpened(silhouette);
    }

    let whole = Region {
        left: 0,
        top: 0,
        right: side,
        bottom: side,
    };

    let mut outline = Mask::new(side, side);
    outline_disk(dim_f32(side) / SIDE_AT_100).dilate(&silhouette, whole, &mut outline);

    let mut pixels = vec![0; side * side];
    Theme::default().paint(&art, &outline, &silhouette, whole, &mut pixels);
    unpremultiply(&mut pixels);

    pixels
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mascot::state::Mouth;

    const SIDES: [usize; 4] = [16, 20, 24, 32];

    fn alpha_and_red(pixel: u32) -> (u8, u8) {
        let [alpha, red, _, _] = pixel.to_be_bytes();

        (alpha, red)
    }

    #[test]
    fn every_icon_has_ink_inside_and_only_outline_along_its_top() {
        for side in SIDES {
            for pose in Pose::ALL {
                let pixels = paint(pose, side);

                assert_eq!(pixels.len(), side * side);

                let is_ink = |pixel: &&u32| {
                    let (alpha, red) = alpha_and_red(**pixel);

                    alpha == 255 && red > 200
                };

                let inked = pixels.iter().filter(is_ink).count();

                assert!(inked > side * side / 3, "{pose:?} at {side}: {inked} inked");
                assert_eq!(
                    pixels[..side].iter().filter(is_ink).count(),
                    0,
                    "{pose:?} at {side}: the head touches the top edge"
                );
            }
        }
    }

    #[test]
    fn chewing_moves_the_mouth_but_not_the_head() {
        for &[closed, open] in Pose::ALL.as_chunks::<2>().0 {
            let (Pose::Eating(_, Mouth::Closed), Pose::Eating(_, Mouth::Open)) = (closed, open)
            else {
                continue;
            };

            let (closed_icon, open_icon) = (paint(closed, 16), paint(open, 16));

            let pixels = || closed_icon.iter().zip(&open_icon);
            let (alpha, red) = (|p: u32| alpha_and_red(p).0, |p: u32| alpha_and_red(p).1);

            assert!(
                pixels().all(|(&a, &b)| alpha(a).abs_diff(alpha(b)) <= 1),
                "{closed:?}: the shape changes"
            );

            assert!(
                pixels().any(|(&a, &b)| red(a).abs_diff(red(b)) > 64),
                "{closed:?}: the mouth does not show"
            );
        }
    }

    #[test]
    fn both_ears_are_light_bumps_above_the_head_at_the_smallest_size() {
        let pixels = paint(Pose::ALL[0], 16);
        let red = |x: usize| alpha_and_red(pixels[16 + x]).1;

        for ear in [3, 12] {
            assert!(red(ear) > 210, "ear at {ear}: {}", red(ear));
        }

        assert!(red(7) < 60, "between the ears: {}", red(7));
    }

    #[test]
    fn both_eyes_are_dark_pixels_on_a_light_face_at_the_smallest_size() {
        let pixels = paint(Pose::ALL[0], 16);
        let red = |x: usize, y: usize| alpha_and_red(pixels[y * 16 + x]).1;

        for eye in [5, 10] {
            assert!(red(eye, 6) < 80, "eye at {eye}: {}", red(eye, 6));
            assert!(red(eye, 5) > 160, "brow above {eye}: {}", red(eye, 5));
        }
    }
}
