use crate::pdf::Picture;

/// Pixels per point: 100 dpi, so a pixel is a quarter of a millimetre.
pub const SCALE: f64 = 100.0 / 72.0;
const CELL: usize = 10;
/// A window is 2 x 2 cells, 5 mm wide, and moves one cell at a time.
/// Each rule is a colour step and how many of the 400 pixels may pass it.
const RULES: [(u8, u32); 2] = [(48, 60), (16, 200)];

/// The worst window of a page. Above 1 the pictures differ, and `area` (left, top, right, bottom)
/// holds every window that does.
#[derive(Clone, Copy, Debug, Default)]
pub struct Spot {
    pub score: f64,
    pub x: usize,
    pub y: usize,
    pub area: [usize; 4],
}

impl Spot {
    pub fn differs(&self) -> bool {
        self.score > 1.0
    }
}

/// Lowest and highest value of each channel in the 3 x 3 pixels around.
fn around(p: &Picture) -> (Vec<u8>, Vec<u8>) {
    let spread = |from: &[u8], step: usize, pick: fn(u8, u8) -> u8| {
        let mut out = from.to_vec();
        let step = step.min(from.len());
        out.iter_mut().zip(&from[step..]).for_each(|(o, v)| *o = pick(*o, *v));
        out[step..].iter_mut().zip(from).for_each(|(o, v)| *o = pick(*o, *v));
        out
    };
    let both = |pick| spread(&spread(&p.data, 4, pick), p.width * 4, pick);
    (both(u8::min), both(u8::max))
}

/// Counts pixels whose colour the other picture does not have within one pixel, which leaves
/// out antialiasing and rounding, and returns the window with the most of them.
pub fn worst(a: &Picture, b: &Picture) -> Spot {
    let (w, h) = (a.width.min(b.width), a.height.min(b.height));
    let ((a_low, a_high), (b_low, b_high)) = (around(a), around(b));
    let (across, down) = (w.div_ceil(CELL), h.div_ceil(CELL));
    let mut cells = vec![[0u32; RULES.len()]; across * down];
    for y in 0..h {
        for x in 0..w {
            let (i, j) = ((y * a.width + x) * 4, (y * b.width + x) * 4);
            let mut step = 0;
            for c in 0..3 {
                let (va, vb) = (a.data[i + c], b.data[j + c]);
                let a_off = va.saturating_sub(b_high[j + c]).max(b_low[j + c].saturating_sub(va));
                let b_off = vb.saturating_sub(a_high[i + c]).max(a_low[i + c].saturating_sub(vb));
                step = step.max(a_off).max(b_off);
            }
            let cell = &mut cells[y / CELL * across + x / CELL];
            for (count, (limit, _)) in cell.iter_mut().zip(RULES) {
                *count += (step > limit) as u32;
            }
        }
    }
    let mut spot = Spot { area: [w, h, 0, 0], ..Spot::default() };
    for y in 0..down {
        for x in 0..across {
            for (rule, (_, most)) in RULES.iter().enumerate() {
                let near = |x: usize, y: usize| if x < across && y < down { cells[y * across + x][rule] } else { 0 };
                let score = (near(x, y) + near(x + 1, y) + near(x, y + 1) + near(x + 1, y + 1)) as f64 / *most as f64;
                if score > spot.score {
                    spot = Spot { score, x: x * CELL, y: y * CELL, ..spot };
                }
                if score > 1.0 {
                    let [left, top, right, bottom] = spot.area;
                    spot.area = [left.min(x * CELL), top.min(y * CELL), right.max(w.min((x + 2) * CELL)), bottom.max(h.min((y + 2) * CELL))];
                }
            }
        }
    }
    spot
}
