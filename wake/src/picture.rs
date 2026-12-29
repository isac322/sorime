//! The icon during a dictation. It is drawn here, because the pictures of some themes are hard to see on some
//! panels, and none of them shows what started the dictation together with the red dot.
use ksni::Icon;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Microphone,
    Keyboard,
}

/// The shapes are described on a square of this size.
const SIDE: f32 = 22.0;
/// For panels of normal and of high resolution.
const SIZES: [i32; 3] = [22, 44, 66];
/// Points in each direction that make a pixel smooth.
const POINTS: i32 = 4;

type Color = [f32; 3];
/// Between light and dark, so that it is seen on both.
const GROUND: Color = [70.0, 98.0, 140.0];
const WHITE: Color = [255.0; 3];
const RED: Color = [232.0, 30.0, 45.0];

/// Whether a point is in a rectangle around `center` with round corners.
fn is_in_box((x, y): (f32, f32), center: (f32, f32), half: (f32, f32), radius: f32) -> bool {
    let (dx, dy) = ((x - center.0).abs() - half.0 + radius, (y - center.1).abs() - half.1 + radius);
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) <= radius
}

fn is_microphone(p: (f32, f32)) -> bool {
    let (x, y) = p;
    let distance = (x - 9.5).hypot(y - 9.0);
    is_in_box(p, (9.5, 7.6), (2.3, 4.2), 2.3)
        || (y >= 9.0 && (3.7..=5.1).contains(&distance))
        || is_in_box(p, (9.5, 15.0), (0.7, 1.6), 0.0)
        || is_in_box(p, (9.5, 16.8), (3.0, 0.7), 0.0)
}

fn is_keyboard(p: (f32, f32)) -> bool {
    let (x, y) = p;
    let key = |from: f32, width: f32, top: f32| (from..from + width).contains(&x) && (top..top + 1.6).contains(&y);
    let row = |top: f32| (0..5).any(|i| key(4.6 + 2.5 * i as f32, 1.6, top));
    is_in_box(p, (10.4, 9.6), (8.0, 5.2), 1.6) && !(row(6.3) || row(8.9) || key(7.1, 6.6, 11.5))
}

fn color(p: (f32, f32), kind: Kind, dot: bool) -> Option<Color> {
    let from_dot = (p.0 - 16.2).hypot(p.1 - 16.2);
    if dot && from_dot <= 5.8 {
        return Some(if from_dot <= 4.7 { RED } else { WHITE });
    }
    let is_drawn = match kind {
        Kind::Microphone => is_microphone(p),
        Kind::Keyboard => is_keyboard(p),
    };
    if is_drawn {
        return Some(WHITE);
    }
    is_in_box(p, (11.0, 11.0), (11.0, 11.0), 4.5).then_some(GROUND)
}

fn draw(size: i32, kind: Kind, dot: bool) -> Icon {
    let mut data = Vec::with_capacity((size * size * 4) as usize);
    let place = |i: i32| (i as f32 + 0.5) / (size * POINTS) as f32 * SIDE;
    for (y, x) in (0..size).flat_map(|y| (0..size).map(move |x| (y, x))) {
        let (mut sum, mut count) = ([0.0; 3], 0.0);
        for (j, i) in (0..POINTS).flat_map(|j| (0..POINTS).map(move |i| (j, i))) {
            if let Some(color) = color((place(x * POINTS + i), place(y * POINTS + j)), kind, dot) {
                sum = std::array::from_fn(|k| sum[k] + color[k]);
                count += 1.0;
            }
        }
        data.push((count * 255.0 / (POINTS * POINTS) as f32) as u8);
        data.extend(sum.map(|s| (s / f32::max(count, 1.0)) as u8));
    }
    Icon { width: size, height: size, data }
}

pub fn pictures(kind: Kind, dot: bool) -> Vec<Icon> {
    SIZES.map(|size| draw(size, kind, dot)).into()
}
