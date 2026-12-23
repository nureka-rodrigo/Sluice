//! The tray icon's graph of the last minute: download up from the middle,
//! upload down from it.

use crate::look::{Flow, Rgb};

/// Width and height in pixels.
pub const SIZE: usize = 32;
/// Seconds the icon covers.
pub const SAMPLES: usize = 60;
const BARS: usize = 15;
/// Seconds in one bar.
const PER_BAR: usize = SAMPLES / BARS;
/// Rows on each side of the middle.
const ROWS: u64 = (SIZE / 2) as u64;
/// The least a full bar stands for, in bytes per second, so a trickle does not
/// look like a flood.
const FLOOR: u64 = 125_000;

/// The graph of `(down, up)` bytes per second, oldest first, as RGBA. `None`
/// when there is nothing to draw.
pub fn render(samples: &[(u64, u64)], wears: Flow) -> Option<Vec<u8>> {
    let recent = &samples[samples.len().saturating_sub(SAMPLES)..];
    // Newest first, each bar the largest of its seconds.
    let bars: Vec<(u64, u64)> = recent
        .rchunks(PER_BAR)
        .map(|chunk| {
            chunk
                .iter()
                .fold((0, 0), |(d, u), &(down, up)| (d.max(down), u.max(up)))
        })
        .collect();
    let peak = bars.iter().map(|&(d, u)| d.max(u)).max().unwrap_or(0);
    if peak == 0 {
        return None;
    }
    let scale = peak.max(FLOOR);
    // Any traffic is at least one row.
    let height = |v: u64| {
        let rows = (u128::from(v) * u128::from(ROWS)).div_ceil(u128::from(scale));
        rows as usize
    };
    let mut image = vec![0; SIZE * SIZE * 4];
    let mut paint = |x: usize, y: usize, Rgb([r, g, b]): Rgb| {
        image[(y * SIZE + x) * 4..][..4].copy_from_slice(&[r, g, b, 255]);
    };
    let middle = SIZE / 2;
    for (age, &(down, up)) in bars.iter().enumerate() {
        let left = 1 + (BARS - 1 - age) * 2;
        for x in left..left + 2 {
            for row in 0..height(down) {
                paint(x, middle - 1 - row, wears.down);
            }
            for row in 0..height(up) {
                paint(x, middle + row, wears.up);
            }
        }
    }
    Some(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLEAR: [u8; 4] = [0, 0, 0, 0];
    const WEARS: Flow = Flow {
        down: Rgb([1, 2, 3]),
        up: Rgb([4, 5, 6]),
    };
    const DOWN: [u8; 4] = [1, 2, 3, 255];
    const UP: [u8; 4] = [4, 5, 6, 255];

    fn px(image: &[u8], x: usize, y: usize) -> [u8; 4] {
        image[(y * 32 + x) * 4..][..4].try_into().unwrap()
    }

    #[test]
    fn quiet_has_no_graph() {
        assert!(render(&[], WEARS).is_none());
        assert!(render(&[(0, 0); 60], WEARS).is_none());
    }

    #[test]
    fn the_newest_second_is_on_the_right() {
        let mut samples = vec![(0, 0); 59];
        samples.push((1_000_000, 500_000));
        let image = render(&samples, WEARS).unwrap();
        assert_eq!(image.len(), 32 * 32 * 4);
        assert_eq!(px(&image, 29, 0), DOWN); // the peak fills the upper half
        assert_eq!(px(&image, 29, 23), UP); // half of it fills 8 rows
        assert_eq!(px(&image, 29, 24), CLEAR);
        assert_eq!(px(&image, 1, 15), CLEAR);
    }

    #[test]
    fn a_trickle_stays_small_but_visible() {
        let image = render(&[(100, 0)], WEARS).unwrap();
        assert_eq!(px(&image, 29, 15), DOWN);
        assert_eq!(px(&image, 29, 14), CLEAR);
    }

    #[test]
    fn old_seconds_fall_off_and_huge_ones_fit() {
        let mut samples = vec![(u64::MAX, u64::MAX)];
        samples.extend([(0, 0); 60]);
        assert!(render(&samples, WEARS).is_none());
        let image = render(&[(u64::MAX, u64::MAX); 60], WEARS).unwrap();
        assert_eq!(px(&image, 1, 0), DOWN);
        assert_eq!(px(&image, 29, 31), UP);
    }
}
