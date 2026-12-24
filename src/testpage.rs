//! The printer test page. All positions are millimetres from the top left of the sheet.
use crate::sheet::MM;
use std::ffi::{CString, c_char, c_double, c_int, c_void};
use std::path::Path;

type Ptr = *mut c_void;

#[repr(C)]
#[derive(Default)]
struct TextExtents {
    x_bearing: c_double,
    y_bearing: c_double,
    width: c_double,
    height: c_double,
    x_advance: c_double,
    y_advance: c_double,
}

unsafe extern "C" {
    fn cairo_pdf_surface_create(path: *const c_char, w: c_double, h: c_double) -> Ptr;
    fn cairo_surface_finish(surface: Ptr);
    fn cairo_surface_status(surface: Ptr) -> c_int;
    fn cairo_surface_destroy(surface: Ptr);
    fn cairo_create(surface: Ptr) -> Ptr;
    fn cairo_destroy(cairo: Ptr);
    fn cairo_status(cairo: Ptr) -> c_int;
    fn cairo_set_source_rgb(cairo: Ptr, r: c_double, g: c_double, b: c_double);
    fn cairo_scale(cairo: Ptr, x: c_double, y: c_double);
    fn cairo_rectangle(cairo: Ptr, x: c_double, y: c_double, w: c_double, h: c_double);
    fn cairo_arc(cairo: Ptr, x: c_double, y: c_double, r: c_double, from: c_double, to: c_double);
    fn cairo_new_path(cairo: Ptr);
    fn cairo_move_to(cairo: Ptr, x: c_double, y: c_double);
    fn cairo_line_to(cairo: Ptr, x: c_double, y: c_double);
    fn cairo_close_path(cairo: Ptr);
    fn cairo_set_line_width(cairo: Ptr, w: c_double);
    fn cairo_fill(cairo: Ptr);
    fn cairo_stroke(cairo: Ptr);
    fn cairo_select_font_face(cairo: Ptr, family: *const c_char, slant: c_int, weight: c_int);
    fn cairo_set_font_size(cairo: Ptr, size: c_double);
    fn cairo_show_text(cairo: Ptr, text: *const c_char);
    fn cairo_text_extents(cairo: Ptr, text: *const c_char, extents: *mut TextExtents);
    fn cairo_show_page(cairo: Ptr);
}

/// Part of the code on the page: raise it when the layout changes.
pub const VERSION: u16 = 1;

/// Outer, inner and centre dot radius of a target.
pub const RING: [f64; 3] = [4.0, 2.7, 1.3];
/// From the sheet's edge to the centre of the outer targets.
const INSET: f64 = 18.0;
/// The solid bar of an edge scale runs from the sheet's edge this far in.
pub const SCALE_LENGTH: f64 = 12.0;
pub const SCALE_WIDTH: f64 = 1.6;
const SCALES_AT: [f64; 2] = [0.3, 0.7];
pub const CELL: f64 = 2.5;
pub const CODE: (usize, usize) = (8, 6);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub width: f64,
    pub height: f64,
}

impl Layout {
    /// The sheet has to hold the marks and fit on an A4 scanner glass.
    pub fn new(width: f64, height: f64) -> Result<Self, String> {
        if width > height {
            return Err("O teste ainda não serve para papel que entra deitado na impressora.".into());
        }
        if !(width >= 88.0 && height >= 125.0) {
            return Err("Este papel é pequeno demais para o teste.".into());
        }
        if width > 217.0 || height > 298.0 {
            return Err("Este papel não cabe no vidro do scanner.".into());
        }
        Ok(Layout { width, height })
    }

    /// Ten in mirrored pairs, and one off centre at the top that breaks the symmetry.
    pub fn targets(&self) -> Vec<(f64, f64)> {
        let mut out: Vec<_> = [INSET, self.height * 0.27, self.height * 0.5, self.height * 0.73, self.height - INSET]
            .iter()
            .flat_map(|&y| [(INSET, y), (self.width - INSET, y)])
            .collect();
        out.push((self.width * 0.42, INSET));
        out
    }

    pub fn scales_at(&self, length: f64) -> [f64; 2] {
        SCALES_AT.map(|f| f * length)
    }

    /// Top left corner of each copy of the code.
    pub fn codes(&self) -> [(f64, f64); 2] {
        let (w, h) = (CODE.0 as f64 * CELL, CODE.1 as f64 * CELL);
        [0.5, 0.66].map(|f| (self.width / 2.0 - w / 2.0, self.height * f - h / 2.0))
    }
}

fn crc(id: u32) -> u16 {
    let mut c: u16 = 0xffff;
    for b in id.to_be_bytes().into_iter().chain(VERSION.to_be_bytes()) {
        c ^= (b as u16) << 8;
        for _ in 0..8 {
            c = if c & 0x8000 != 0 { (c << 1) ^ 0x1021 } else { c << 1 };
        }
    }
    c
}

/// 32 bits of test id and a checksum, row by row.
pub fn code_bits(id: u32) -> [bool; CODE.0 * CODE.1] {
    let all = ((id as u64) << 16) | crc(id) as u64;
    std::array::from_fn(|i| all >> (47 - i) & 1 == 1)
}

pub fn read_code(bits: &[bool]) -> Option<u32> {
    let all = bits.iter().fold(0u64, |n, &b| n << 1 | b as u64);
    let id = (all >> 16) as u32;
    (bits.len() == CODE.0 * CODE.1 && all as u16 == crc(id)).then_some(id)
}

pub fn id_text(id: u32) -> String {
    format!("{:04X}-{:04X}", id >> 16, id & 0xffff)
}

struct Pen(Ptr);

impl Pen {
    fn bar(&self, x: f64, y: f64, w: f64, h: f64) {
        unsafe {
            cairo_rectangle(self.0, x, y, w, h);
            cairo_fill(self.0);
        }
    }

    fn disc(&self, x: f64, y: f64, r: f64, white: bool) {
        let v = if white { 1.0 } else { 0.0 };
        unsafe {
            cairo_new_path(self.0);
            cairo_set_source_rgb(self.0, v, v, v);
            cairo_arc(self.0, x, y, r, 0.0, std::f64::consts::TAU);
            cairo_fill(self.0);
            cairo_set_source_rgb(self.0, 0.0, 0.0, 0.0);
        }
    }

    fn shape(&self, points: &[(f64, f64)], line: Option<f64>) {
        unsafe {
            cairo_new_path(self.0);
            for &(x, y) in points {
                cairo_line_to(self.0, x, y);
            }
            cairo_close_path(self.0);
            if let Some(w) = line {
                cairo_set_line_width(self.0, w);
                cairo_stroke(self.0);
            } else {
                cairo_fill(self.0);
            }
        }
    }

    fn font(&self, size: f64, bold: bool) {
        unsafe {
            cairo_select_font_face(self.0, c"sans-serif".as_ptr(), 0, bold as c_int);
            cairo_set_font_size(self.0, size);
        }
    }

    fn width(&self, text: &str) -> f64 {
        let mut e = TextExtents::default();
        unsafe { cairo_text_extents(self.0, CString::new(text).unwrap_or_default().as_ptr(), &mut e) };
        e.x_advance
    }

    fn text(&self, x: f64, y: f64, text: &str) {
        unsafe {
            cairo_move_to(self.0, x, y);
            cairo_show_text(self.0, CString::new(text).unwrap_or_default().as_ptr());
            cairo_new_path(self.0);
        }
    }

    fn centred(&self, x: f64, y: f64, text: &str) {
        self.text(x - self.width(text) / 2.0, y, text);
    }

    /// Returns the y of the line after the last one.
    fn wrapped(&self, x: f64, mut y: f64, room: f64, step: f64, text: &str) -> f64 {
        let mut line = String::new();
        for word in text.split(' ') {
            let longer = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if self.width(&longer) > room && !line.is_empty() {
                self.text(x, y, &line);
                y += step;
                line = word.to_string();
            } else {
                line = longer;
            }
        }
        self.text(x, y, &line);
        y + step
    }

    /// `at` maps (distance from the edge, position along it) to the sheet.
    fn edge_scale(&self, at: impl Fn(f64, f64) -> (f64, f64)) {
        let block = |d0: f64, d1: f64, p0: f64, p1: f64| {
            let (a, b) = (at(d0, p0), at(d1, p1));
            self.bar(a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs());
        };
        block(0.0, SCALE_LENGTH, -SCALE_WIDTH / 2.0, SCALE_WIDTH / 2.0);
        self.font(2.3, false);
        for mm in 0..=10 {
            let d = mm as f64;
            let long = mm % 5 == 0;
            block(d - 0.1, d + 0.1, SCALE_WIDTH / 2.0, if long { 3.4 } else { 2.2 });
            if long && mm > 0 {
                let (x, y) = at(d, 5.2);
                self.centred(x, y + 0.8, &mm.to_string());
            }
        }
    }
}

const STEPS: [&str; 4] = [
    "Abra a tampa do scanner.",
    "Ponha esta folha no vidro, com este lado para baixo, perto do canto que tem a seta. Deixe uma folga de uns 3 mm em cima e do lado.",
    "Feche a tampa devagar, para a folha não sair do lugar.",
    "Volte ao computador e continue por lá.",
];

fn draw(pen: &Pen, l: &Layout, id: u32, about: &str) {
    let (w, h) = (l.width, l.height);
    let big = w > 140.0;
    for (x, y) in l.targets() {
        pen.disc(x, y, RING[0], false);
        pen.disc(x, y, RING[1], true);
        pen.disc(x, y, RING[2], false);
    }
    for p in l.scales_at(h) {
        pen.edge_scale(|d, a| (d, p + a));
        pen.edge_scale(|d, a| (w - d, p + a));
    }
    for p in l.scales_at(w) {
        pen.edge_scale(|d, a| (p + a, d));
        pen.edge_scale(|d, a| (p + a, h - d));
    }
    for (x, y) in l.codes() {
        for (i, _) in code_bits(id).iter().enumerate().filter(|(_, b)| **b) {
            pen.bar(x + (i % CODE.0) as f64 * CELL, y + (i / CODE.0) as f64 * CELL, CELL, CELL);
        }
    }

    let (left, right) = (26.0, w - 26.0);
    let size = if big { 4.4 } else { 2.3 };
    let mut y = if big { 42.0 } else { 29.5 };
    let head = if big { 9.0 } else { 3.6 };
    // The arrow points to the top of the sheet.
    let (ax, a) = (left + head * 0.35, head);
    pen.shape(&[(ax, y - a * 0.85), (ax + a * 0.38, y - a * 0.4), (ax - a * 0.38, y - a * 0.4)], None);
    pen.bar(ax - a * 0.12, y - a * 0.42, a * 0.24, a * 0.42);
    pen.font(head, true);
    pen.text(left + head, y, "Teste da impressora");
    y += head * 0.8;
    pen.font(size, false);
    pen.text(left + head, y, about);
    y += size * if big { 3.4 } else { 1.6 };
    let room = if big { right - left - 62.0 } else { right - left - size * 1.6 };
    let top = y;
    for (i, step) in STEPS.iter().enumerate() {
        pen.font(size, true);
        pen.text(left, y, &(i + 1).to_string());
        pen.font(size, false);
        y = pen.wrapped(left + size * 1.6, y, room, size * if big { 1.35 } else { 1.15 }, step) + if big { size * 0.6 } else { 0.0 };
    }

    if big {
        // The glass seen from above, with the sheet near its corner.
        let (gx, gy, gw, gh) = (right - 46.0, top - 3.0, 46.0, 62.0);
        pen.shape(&[(gx, gy), (gx + gw, gy), (gx + gw, gy + gh), (gx, gy + gh)], Some(0.8));
        let (sx, sy, sw, sh) = (gx + 4.0, gy + 4.0, 35.0, 49.5);
        pen.shape(&[(sx, sy), (sx + sw, sy), (sx + sw, sy + sh), (sx, sy + sh)], Some(0.35));
        pen.shape(&[(gx - 1.2, gy - 1.2), (gx - 5.4, gy - 2.6), (gx - 2.6, gy - 5.4)], None);
        pen.font(3.2, false);
        pen.centred(sx + sw / 2.0, sy + sh / 2.0 - 1.0, "folha virada");
        pen.centred(sx + sw / 2.0, sy + sh / 2.0 + 3.4, "para baixo");
    }

    pen.font(if big { 3.4 } else { 2.3 }, false);
    let below = l.codes()[1].1 + CODE.1 as f64 * CELL;
    pen.centred(w / 2.0, below + if big { 6.0 } else { 3.0 }, &format!("Teste {}", id_text(id)));
    // Checked with a real ruler, so it needs no scanner.
    let (length, ry) = if big { (100.0, h - 45.0) } else { (50.0, h - 24.0) };
    let x0 = w / 2.0 - length / 2.0;
    pen.bar(x0, ry, length, 0.3);
    for x in [x0, x0 + length] {
        pen.bar(x - 0.15, ry - 1.8, 0.3, 3.9);
    }
    pen.centred(w / 2.0, ry - 1.4, &format!("Na régua, esta linha mede {} cm", length / 10.0));
}

/// `about` is what is being tested, such as "A4 sem bordas, qualidade alta".
pub fn write(out: &Path, layout: &Layout, id: u32, about: &str) -> Result<(), String> {
    let c_out = CString::new(out.as_os_str().as_encoded_bytes()).map_err(|e| e.to_string())?;
    unsafe {
        let surface = cairo_pdf_surface_create(c_out.as_ptr(), layout.width * MM, layout.height * MM);
        let cairo = cairo_create(surface);
        cairo_scale(cairo, MM, MM);
        cairo_set_source_rgb(cairo, 0.0, 0.0, 0.0);
        draw(&Pen(cairo), layout, id, about);
        cairo_show_page(cairo);
        let drawn = cairo_status(cairo);
        cairo_destroy(cairo);
        cairo_surface_finish(surface);
        let saved = cairo_surface_status(surface);
        cairo_surface_destroy(surface);
        if drawn != 0 || saved != 0 { Err("Não consegui gravar a folha de teste.".into()) } else { Ok(()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_survives_and_rejects_damage() {
        for id in [0, 1, 0xffff_ffff, 0x1234_abcd] {
            let bits = code_bits(id);
            assert_eq!(read_code(&bits), Some(id));
            for i in 0..bits.len() {
                let mut bad = bits;
                bad[i] = !bad[i];
                assert_eq!(read_code(&bad), None);
            }
        }
        assert_eq!(read_code(&[false; 48]), None);
        assert_eq!(read_code(&[true; 48]), None);
        assert_eq!(read_code(&[true; 47]), None);
    }

    #[test]
    fn targets_look_different_in_every_direction() {
        for (w, h) in [(210.0, 297.0), (101.6, 152.4)] {
            let points = Layout::new(w, h).unwrap().targets();
            let ways: [fn(f64, f64) -> (f64, f64); 3] = [|x, y| (-x, -y), |x, y| (-x, y), |x, y| (x, -y)];
            for way in ways {
                let same = points.iter().filter(|p| {
                    let (x, y) = way(p.0 - w / 2.0, p.1 - h / 2.0);
                    points.iter().any(|q| (q.0 - w / 2.0 - x).hypot(q.1 - h / 2.0 - y) < 5.0)
                });
                assert_eq!(same.count(), points.len() - 1);
            }
        }
    }

    #[test]
    fn refuses_paper_that_cannot_be_tested() {
        assert!(Layout::new(210.0, 297.0).is_ok() && Layout::new(101.6, 152.4).is_ok() && Layout::new(89.0, 127.0).is_ok());
        assert!(Layout::new(50.0, 80.0).is_err() && Layout::new(297.0, 420.0).is_err() && Layout::new(216.0, 356.0).is_err());
        assert!(Layout::new(f64::NAN, 297.0).is_err() && Layout::new(210.0, f64::NAN).is_err());
        assert!(Layout::new(152.4, 101.6).is_err_and(|e| e.contains("deitado")));
    }
}
