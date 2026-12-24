//! Finds the marks of the test page in a scan and says what the printer did to the sheet.
//!
//! Lengths are millimetres as the scanner sees them. "Left" and "top" are those of the printed page,
//! however it lies on the glass.
use crate::testpage::{self, CELL, CODE, Layout, RING, SCALE_LENGTH};
use crate::jpeg;
use crate::pdf::Document;
use crate::selftest::assemble;
use std::ffi::{c_double, c_int, c_uchar, c_uint, c_void};
use std::fs::File;
use std::io::{Read, Seek};

type Ptr = *mut c_void;
type Point = (f64, f64);
type Source = extern "C" fn(Ptr, *mut c_uchar, c_uint) -> c_int;

unsafe extern "C" {
    fn cairo_image_surface_create_from_png_stream(read: Source, from: Ptr) -> Ptr;
    fn cairo_image_surface_create(format: c_int, w: c_int, h: c_int) -> Ptr;
    fn cairo_image_surface_get_data(surface: Ptr) -> *const c_uchar;
    fn cairo_image_surface_get_stride(surface: Ptr) -> c_int;
    fn cairo_surface_flush(surface: Ptr);
    fn cairo_surface_status(surface: Ptr) -> c_int;
    fn cairo_surface_destroy(surface: Ptr);
    fn cairo_create(surface: Ptr) -> Ptr;
    fn cairo_destroy(cairo: Ptr);
    fn cairo_set_source_rgb(cairo: Ptr, r: c_double, g: c_double, b: c_double);
    fn cairo_set_source_surface(cairo: Ptr, surface: Ptr, x: c_double, y: c_double);
    fn cairo_paint(cairo: Ptr);
}

/// Flatbeds are off by up to about this much, and the scan alone cannot tell it from the printer.
pub const SCANNER_ERROR: f64 = 0.5;
/// Percent. The faults to catch start at 3%; a right print on a poor scanner stays under 1%.
pub const SCALE_LIMIT: f64 = 1.0;
/// Millimetres. Paper feed alone moves a page by up to about 1 mm.
pub const POSITION_LIMIT: f64 = 1.5;
pub const LOSS_LIMIT: f64 = 1.5;
/// Degrees: 3 mm over the length of an A4 page.
pub const SKEW_LIMIT: f64 = 0.6;

/// An A4 glass at 600 dpi has 36 million.
const MAX_PIXELS: usize = 40_000_000;
/// Those pixels in colour, unpacked.
pub const MAX_BYTES: u64 = 120_000_000;
/// For the pages of a PDF, which have a size and no pixels.
const DPI: f64 = 300.0;

pub struct Scan {
    pub width: usize,
    pub height: usize,
    pub grey: Vec<u8>,
    pub dpi: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

pub const SIDES: [Side; 4] = [Side::Left, Side::Right, Side::Top, Side::Bottom];

/// How much of the page is missing at one side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Loss {
    Seen(f64),
    /// The scan ends before the edge scale does; infinite when none of it shows.
    AtMost(f64),
}

#[derive(Clone, Copy, Debug)]
pub struct Expected {
    pub id: u32,
    pub layout: Layout,
    /// What the printer says it cannot print, in the order of `SIDES`.
    pub margins: [f64; 4],
}

#[derive(Clone, Debug)]
pub struct Measurement {
    /// Percent across and along the page.
    pub scale: [f64; 2],
    /// Millimetres across and along the page, as drawn.
    pub size: [f64; 2],
    pub mirrored: bool,
    /// The page is turned a quarter on its paper.
    pub sideways: bool,
    /// Paper beyond the page's own edge; negative when the edge fell off the paper. Order of `SIDES`.
    pub gap: [Option<f64>; 4],
    /// Print against paper, in degrees.
    pub skew: Option<f64>,
    pub lost: [Loss; 4],
    /// How the sheet lay on the glass, clockwise. Says nothing about the printer.
    #[cfg_attr(not(test), allow(dead_code))]
    pub placed: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Unmeasured {
    Resolution,
    Blank,
    NoMarks,
    Code,
    OtherPage(u32),
    Distorted,
    /// The page lies across the glass and the paper's edges do not show why.
    Across,
    PaperSize(f64, f64),
    ScansDisagree,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    Mirrored,
    Sideways,
    Scale(f64, f64),
    Moved(f64, f64),
    Skewed(f64),
    Lost(Side, f64),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Verified,
    /// Size, direction and edges are right; the edges of the paper did not show on all sides, so the position is not sure.
    VerifiedExceptPosition,
    /// Nothing wrong was seen, but the scan does not show these sides.
    Incomplete(Vec<Side>),
    Wrong(Vec<Problem>),
}

// ---- Loading ----

impl Scan {
    /// What scanimage writes. It does not say its resolution.
    pub fn from_pnm(bytes: &[u8], dpi: f64) -> Result<Scan, String> {
        pnm(bytes, dpi)
    }

    /// An image scanned by another program: PNG, JPEG, or the first page of a PDF.
    /// Its real size is all that counts here, so a file that does not say its resolution is of no use.
    pub fn from_file(mut file: File) -> Result<Scan, String> {
        let failed = |e: std::io::Error| format!("Não consegui abrir a imagem: {e}");
        if file.metadata().map_err(failed)?.len() > MAX_BYTES {
            return Err(TOO_BIG.into());
        }
        let mut bytes = Vec::new();
        file.rewind().map_err(failed)?;
        file.take(MAX_BYTES).read_to_end(&mut bytes).map_err(failed)?;
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            png(&bytes)
        } else if bytes.starts_with(b"\xff\xd8") {
            photo(&bytes)
        } else if bytes[..bytes.len().min(1024)].windows(5).any(|w| w == b"%PDF-") {
            page(&bytes, DPI)
        } else {
            Err("Este arquivo não é uma imagem PNG ou JPEG, nem um PDF.".into())
        }
    }
}

const BROKEN: &str = "A imagem está danificada ou incompleta.";
const TOO_BIG: &str = "A imagem é grande demais. Escaneie de novo em 300 dpi.";
const NO_DPI: &str = "A imagem não diz com que resolução foi escaneada, e sem isso não dá para saber o tamanho. Escaneie de novo e salve como PDF.";

extern "C" fn feed(from: Ptr, to: *mut c_uchar, count: c_uint) -> c_int {
    // SAFETY: `from` is the slice given below, and cairo gives room for `count` bytes.
    let (from, to) = unsafe { (&mut *from.cast::<&[u8]>(), std::slice::from_raw_parts_mut(to, count as usize)) };
    // 10 is cairo's "read error".
    if from.read_exact(to).is_ok() { 0 } else { 10 }
}

fn png(bytes: &[u8]) -> Result<Scan, String> {
    let number = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let (width, height) = (number(16).ok_or(BROKEN)?, number(20).ok_or(BROKEN)?);
    if width == 0 || height == 0 {
        return Err(BROKEN.into());
    }
    if width.saturating_mul(height) > MAX_PIXELS || width.max(height) > 32_767 {
        return Err(TOO_BIG.into());
    }
    let mut dpi = None;
    let mut at = 8;
    while let (Some(size), Some(kind)) = (number(at), bytes.get(at + 4..at + 8)) {
        if kind == b"pHYs"
            && let (Some(per_metre), Some(1)) = (number(at + 8), bytes.get(at + 16))
        {
            dpi = Some(per_metre as f64 * 0.0254);
        }
        if kind == b"IDAT" {
            break;
        }
        at += size + 12;
    }
    let dpi = dpi.ok_or(NO_DPI)?;
    let mut left = bytes;
    unsafe {
        let source = cairo_image_surface_create_from_png_stream(feed, (&raw mut left).cast());
        if cairo_surface_status(source) != 0 {
            cairo_surface_destroy(source);
            return Err(BROKEN.into());
        }
        let surface = cairo_image_surface_create(1, width as c_int, height as c_int);
        let cairo = cairo_create(surface);
        cairo_set_source_rgb(cairo, 1.0, 1.0, 1.0);
        cairo_paint(cairo);
        cairo_set_source_surface(cairo, source, 0.0, 0.0);
        cairo_paint(cairo);
        cairo_surface_flush(surface);
        let raw = cairo_image_surface_get_data(surface);
        let stride = cairo_image_surface_get_stride(surface) as usize;
        let mut grey = Vec::with_capacity(width * height);
        if !raw.is_null() {
            for y in 0..height {
                let row = std::slice::from_raw_parts(raw.add(y * stride), width * 4);
                grey.extend(row.chunks_exact(4).map(|p| ((p[0] as u32 + 2 * p[1] as u32 + p[2] as u32) >> 2) as u8));
            }
        }
        cairo_destroy(cairo);
        cairo_surface_destroy(surface);
        cairo_surface_destroy(source);
        if grey.is_empty() { Err(BROKEN.into()) } else { Ok(Scan { width, height, grey, dpi }) }
    }
}

/// Poppler reads the JPEG, as the only picture of a page of the same size.
fn photo(bytes: &[u8]) -> Result<Scan, String> {
    let info = jpeg::info(bytes).ok_or(BROKEN)?;
    if jpeg::cut(bytes) {
        return Err(BROKEN.into());
    }
    if info.width.saturating_mul(info.height) > MAX_PIXELS {
        return Err(TOO_BIG.into());
    }
    let dpi = info.dpi.ok_or(NO_DPI)?;
    let colours = if info.channels == 1 { "/DeviceGray" } else { "/DeviceRGB" };
    let (w, h) = (info.width as f64 / dpi * 72.0, info.height as f64 / dpi * 72.0);
    let draw = format!("{w} 0 0 {h} 0 0 cm /P Do");
    let head = format!("<</Type/XObject/Subtype/Image/Width {}/Height {}/ColorSpace{colours}/BitsPerComponent 8/Filter/DCTDecode/Length {}>>stream\n", info.width, info.height, bytes.len());
    let pdf = assemble(&[
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 {w} {h}]/Resources<</XObject<</P 5 0 R>>>>/Contents 4 0 R>>").into_bytes(),
        format!("<</Length {}>>stream\n{draw}\nendstream", draw.len()).into_bytes(),
        [head.as_bytes(), bytes, b"\nendstream"].concat(),
    ]);
    page(&pdf, dpi)
}

fn page(pdf: &[u8], dpi: f64) -> Result<Scan, String> {
    let doc = Document::from_bytes(pdf).map_err(|_| BROKEN)?;
    let (w, h) = doc.sizes[0];
    if w * h * (dpi / 72.0).powi(2) > MAX_PIXELS as f64 {
        return Err(TOO_BIG.into());
    }
    let picture = doc.raster(0, dpi / 72.0, false).ok_or(BROKEN)?;
    Ok(Scan { width: picture.width, height: picture.height, grey: picture.grey(), dpi })
}

fn pnm(bytes: &[u8], dpi: f64) -> Result<Scan, String> {
    let kind = match bytes.get(..2) {
        Some(b"P4") => 4,
        Some(b"P5") => 5,
        Some(b"P6") => 6,
        _ => return Err(BROKEN.into()),
    };
    let mut at = 2;
    let mut number = || -> Option<usize> {
        loop {
            match bytes.get(at)? {
                b'#' => at += bytes[at..].iter().position(|b| *b == b'\n')?,
                b if b.is_ascii_whitespace() => at += 1,
                _ => break,
            }
        }
        let end = at + bytes[at..].iter().position(|b| !b.is_ascii_digit())?;
        let value = std::str::from_utf8(&bytes[at..end]).ok()?.parse().ok()?;
        at = end;
        Some(value)
    };
    let (width, height) = (number().ok_or(BROKEN)?, number().ok_or(BROKEN)?);
    let most = if kind == 4 { 1 } else { number().ok_or(BROKEN)? };
    if width == 0 || height == 0 || most == 0 || most > 65535 {
        return Err(BROKEN.into());
    }
    if width.saturating_mul(height) > MAX_PIXELS {
        return Err(TOO_BIG.into());
    }
    let data = bytes.get(at + 1..).ok_or(BROKEN)?;
    let deep = if most > 255 { 2 } else { 1 };
    let row = match kind {
        4 => width.div_ceil(8),
        5 => width * deep,
        _ => width * 3 * deep,
    };
    if data.len() < row * height {
        return Err(BROKEN.into());
    }
    let sample = |i: usize| {
        let v = if deep == 2 { (data[i * 2] as usize) << 8 | data[i * 2 + 1] as usize } else { data[i] as usize };
        v.min(most) * 255 / most
    };
    let grey = (0..width * height)
        .map(|i| match kind {
            4 => if data[i / width * row + i % width / 8] >> (7 - i % width % 8) & 1 == 1 { 0 } else { 255 },
            5 => sample(i) as u8,
            _ => ((sample(i * 3) + 2 * sample(i * 3 + 1) + sample(i * 3 + 2)) / 4) as u8,
        })
        .collect();
    Ok(Scan { width, height, grey, dpi })
}

// ---- Ink against the paper around it ----

struct View {
    w: usize,
    h: usize,
    /// Pixels per millimetre.
    k: f64,
    grey: Vec<f32>,
    /// 0 is paper, 1 is full ink.
    ink: Vec<f32>,
    depth: f64,
}

const TILE: f64 = 12.0;
const MIN_DEPTH: f64 = 30.0;

impl View {
    fn new(scan: &Scan) -> Result<View, Unmeasured> {
        let (mm_w, mm_h) = (scan.width as f64 / scan.dpi * 25.4, scan.height as f64 / scan.dpi * 25.4);
        // Larger than any A4 or legal glass, or too coarse: the resolution given is not the real one.
        if !(scan.dpi >= 100.0) || mm_w.min(mm_h) > 320.0 || mm_w.max(mm_h) > 440.0 || scan.grey.len() != scan.width * scan.height {
            return Err(Unmeasured::Resolution);
        }
        let f = ((scan.dpi / 140.0) as usize).max(1);
        let (w, h) = (scan.width / f, scan.height / f);
        let k = scan.dpi / 25.4 / f as f64;
        if (w as f64) < 40.0 * k || (h as f64) < 40.0 * k {
            return Err(Unmeasured::NoMarks);
        }
        let mut grey = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let sum: u32 = (0..f).map(|j| scan.grey[(y * f + j) * scan.width + x * f..][..f].iter().map(|v| *v as u32).sum::<u32>()).sum();
                grey.push(sum as f32 / (f * f) as f32);
            }
        }
        let paper = paper_level(&grey, w, h, (TILE * k) as usize);
        let mut ink: Vec<f32> = grey.iter().zip(&paper).map(|(g, p)| p - g).collect();
        let mut histogram = [0usize; 256];
        for v in &ink {
            histogram[v.clamp(0.0, 255.0) as usize] += 1;
        }
        let mut left = ink.len() / 200;
        let depth = (0..256).rev().find(|&i| {
            let enough = histogram[i] > left;
            left = left.saturating_sub(histogram[i]);
            enough
        });
        let depth = depth.unwrap_or(0) as f64;
        if depth < MIN_DEPTH {
            return Err(Unmeasured::Blank);
        }
        ink.iter_mut().for_each(|v| *v /= depth as f32);
        Ok(View { w, h, k, grey, ink, depth })
    }

    fn at(&self, plane: &[f32], (x, y): Point) -> Option<f64> {
        let (x, y) = (x * self.k - 0.5, y * self.k - 0.5);
        if !(x >= 0.0 && y >= 0.0 && x < (self.w - 1) as f64 && y < (self.h - 1) as f64) {
            return None;
        }
        let (i, j) = (y as usize * self.w + x as usize, (x.fract(), y.fract()));
        let mix = |a: f32, b: f32| a as f64 * (1.0 - j.0) + b as f64 * j.0;
        Some(mix(plane[i], plane[i + 1]) * (1.0 - j.1) + mix(plane[i + self.w], plane[i + self.w + 1]) * j.1)
    }
}

/// Brightness of the paper around each pixel: the bright part of a tile, smoothed.
fn paper_level(grey: &[f32], w: usize, h: usize, tile: usize) -> Vec<f32> {
    let (tw, th) = (w.div_ceil(tile), h.div_ceil(tile));
    let mut level = vec![0f32; tw * th];
    for ty in 0..th {
        for tx in 0..tw {
            let mut seen: Vec<f32> = Vec::new();
            for y in (ty * tile..((ty + 1) * tile).min(h)).step_by(2) {
                seen.extend(grey[y * w..][tx * tile..((tx + 1) * tile).min(w)].iter().step_by(2));
            }
            let nth = seen.len() * 4 / 5;
            level[ty * tw + tx] = *seen.select_nth_unstable_by(nth, f32::total_cmp).1;
        }
    }
    let brightest: Vec<f32> = (0..tw * th)
        .map(|i| {
            let (x, y) = (i % tw, i / tw);
            let near = (y.saturating_sub(1)..(y + 2).min(th)).flat_map(|b| (x.saturating_sub(1)..(x + 2).min(tw)).map(move |a| (a, b)));
            near.map(|(a, b)| level[b * tw + a]).fold(0.0, f32::max)
        })
        .collect();
    let spot = |v: usize, n: usize| {
        let p = ((v as f32 + 0.5) / tile as f32 - 0.5).clamp(0.0, (n - 1) as f32);
        (p as usize, (p as usize + 1).min(n - 1), p.fract())
    };
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        let (y0, y1, fy) = spot(y, th);
        for x in 0..w {
            let (x0, x1, fx) = spot(x, tw);
            let row = |r: usize| brightest[r * tw + x0] * (1.0 - fx) + brightest[r * tw + x1] * fx;
            out.push(row(y0) * (1.0 - fy) + row(y1) * fy);
        }
    }
    out
}

// ---- Targets ----

struct Blob {
    x0: usize,
    x1: usize,
    y0: usize,
    y1: usize,
    area: usize,
}

fn blobs(v: &View) -> Vec<Blob> {
    let mut left: Vec<bool> = v.ink.iter().map(|i| *i > 0.5).collect();
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for start in 0..left.len() {
        if !std::mem::take(&mut left[start]) {
            continue;
        }
        let mut b = Blob { x0: v.w, x1: 0, y0: v.h, y1: 0, area: 0 };
        stack.push(start);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % v.w, i / v.w);
            b = Blob { x0: b.x0.min(x), x1: b.x1.max(x), y0: b.y0.min(y), y1: b.y1.max(y), area: b.area + 1 };
            for ny in y.saturating_sub(1)..(y + 2).min(v.h) {
                for nx in x.saturating_sub(1)..(x + 2).min(v.w) {
                    if std::mem::take(&mut left[ny * v.w + nx]) {
                        stack.push(ny * v.w + nx);
                    }
                }
            }
        }
        out.push(b);
    }
    out
}

/// Centres of the rings that hold a dot, and their typical size against the page's.
fn rings(v: &View) -> (Vec<Point>, f64) {
    let shapes: Vec<(Point, f64, f64)> = blobs(v)
        .iter()
        .filter_map(|b| {
            let (w, h) = ((b.x1 - b.x0 + 1) as f64 / v.k, (b.y1 - b.y0 + 1) as f64 / v.k);
            let centre = ((b.x0 + b.x1 + 1) as f64 / 2.0 / v.k, (b.y0 + b.y1 + 1) as f64 / 2.0 / v.k);
            let round = w / h > 0.75 && w / h < 1.33 && w > 1.0 && w < 13.0;
            round.then_some((centre, (w + h) / 2.0, b.area as f64 / v.k / v.k / (w * h)))
        })
        .collect();
    let full = 2.0 * RING[0];
    let (mut out, mut sizes) = (Vec::new(), Vec::new());
    for (c, size, fill) in &shapes {
        if *size < 0.55 * full || *size > 1.45 * full || *fill < 0.25 || *fill > 0.62 {
            continue;
        }
        let dot = shapes.iter().any(|(d, s, f)| {
            (d.0 - c.0).hypot(d.1 - c.1) < 0.08 * size && (s / size - RING[2] / RING[0]).abs() < 0.12 && *f > 0.6
        });
        if dot {
            out.push(centre_of_ink(v, *c, size * 0.6));
            sizes.push(size / full);
        }
    }
    sizes.sort_by(f64::total_cmp);
    (out, sizes.get(sizes.len() / 2).copied().unwrap_or(1.0))
}

fn centre_of_ink(v: &View, mut c: Point, r: f64) -> Point {
    for _ in 0..3 {
        let (mut sum, mut sx, mut sy) = (0.0, 0.0, 0.0);
        let range = |m: f64, n: usize| ((m - r) * v.k).max(0.0) as usize..(((m + r) * v.k).ceil() as usize).min(n);
        for y in range(c.1, v.h) {
            for x in range(c.0, v.w) {
                let (px, py) = ((x as f64 + 0.5) / v.k, (y as f64 + 0.5) / v.k);
                if (px - c.0).hypot(py - c.1) < r {
                    let ink = (v.ink[y * v.w + x] as f64 - 0.15).clamp(0.0, 1.0);
                    sum += ink;
                    sx += ink * px;
                    sy += ink * py;
                }
            }
        }
        if sum > 0.0 {
            c = (sx / sum, sy / sum);
        }
    }
    c
}

// ---- Where the page is in the scan ----

/// Page millimetres to scan millimetres: x' = a x + b y + e, y' = c x + d y + f.
#[derive(Clone, Copy, Debug)]
struct Fit {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    e: f64,
    f: f64,
}

impl Fit {
    fn to(&self, (x, y): Point) -> Point {
        (self.a * x + self.b * y + self.e, self.c * x + self.d * y + self.f)
    }

    fn scale(&self) -> [f64; 2] {
        [self.a.hypot(self.c), self.b.hypot(self.d)]
    }

    fn mirrored(&self) -> bool {
        self.a * self.d - self.b * self.c < 0.0
    }

    /// Clockwise, in degrees.
    fn turn(&self) -> f64 {
        (-self.b).atan2(self.d).to_degrees()
    }

    fn plausible(&self) -> bool {
        let [sx, sy] = self.scale();
        let lean = (self.a * self.b + self.c * self.d) / (sx * sy);
        (0.55..1.45).contains(&sx) && (0.55..1.45).contains(&sy) && lean.abs() < 0.03
    }

    /// Least squares over (page, scan) pairs.
    fn new(pairs: &[(Point, Point)]) -> Option<Fit> {
        let n = pairs.len() as f64;
        let mean = |f: fn(&(Point, Point)) -> f64| pairs.iter().map(f).sum::<f64>() / n;
        let (mx, my, mu, mv) = (mean(|p| p.0.0), mean(|p| p.0.1), mean(|p| p.1.0), mean(|p| p.1.1));
        let (mut xx, mut xy, mut yy, mut xu, mut yu, mut xv, mut yv) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        for ((x, y), (u, v)) in pairs {
            let (x, y, u, v) = (x - mx, y - my, u - mu, v - mv);
            xx += x * x;
            xy += x * y;
            yy += y * y;
            xu += x * u;
            yu += y * u;
            xv += x * v;
            yv += y * v;
        }
        let det = xx * yy - xy * xy;
        if det < 0.02 * (xx + yy) * (xx + yy) {
            return None;
        }
        let (a, b) = ((xu * yy - yu * xy) / det, (yu * xx - xu * xy) / det);
        let (c, d) = ((xv * yy - yv * xy) / det, (yv * xx - xv * xy) / det);
        Some(Fit { a, b, c, d, e: mu - a * mx - b * my, f: mv - c * mx - d * my })
    }
}

fn matched(fit: &Fit, page: &[Point], seen: &[Point], reach: f64) -> Vec<(Point, Point)> {
    page.iter()
        .filter_map(|p| {
            let q = fit.to(*p);
            let near = seen.iter().min_by(|a, b| (a.0 - q.0).hypot(a.1 - q.1).total_cmp(&(b.0 - q.0).hypot(b.1 - q.1)))?;
            ((near.0 - q.0).hypot(near.1 - q.1) < reach).then_some((*p, *near))
        })
        .collect()
}

const MIN_MARKS: usize = 5;

/// The best fit for each way the page can lie: four directions, plain and mirrored.
///
/// `size` is that of the rings: evenly spaced marks also fit at a wrong size when the outer ones are missing.
fn candidates(page: &[Point], seen: &[Point], size: f64) -> Vec<(Fit, Vec<(Point, Point)>)> {
    let fits_size = |fit: &Fit| fit.plausible() && fit.scale().iter().all(|s| (s / size - 1.0).abs() < 0.12);
    let mut best: [Option<(Fit, usize)>; 8] = [None; 8];
    let n = page.len();
    let seen = &seen[..seen.len().min(30)];
    for i in 0..n {
        for j in i + 1..n {
            for k in j + 1..n {
                for a in 0..seen.len() {
                    for b in (0..seen.len()).filter(|b| *b != a) {
                        // Two marks already give the size; most pairs stop here.
                        let ratio = (seen[a].0 - seen[b].0).hypot(seen[a].1 - seen[b].1) / (page[i].0 - page[j].0).hypot(page[i].1 - page[j].1);
                        if (ratio / size - 1.0).abs() > 0.12 {
                            continue;
                        }
                        for c in (0..seen.len()).filter(|c| *c != a && *c != b) {
                            let Some(fit) = Fit::new(&[(page[i], seen[a]), (page[j], seen[b]), (page[k], seen[c])]).filter(fits_size) else { continue };
                            let way = (fit.turn() / 90.0).round().rem_euclid(4.0) as usize + 4 * fit.mirrored() as usize;
                            let hits = matched(&fit, page, seen, 1.0).len();
                            if hits >= MIN_MARKS && best[way].is_none_or(|(_, most)| hits > most) {
                                best[way] = Some((fit, hits));
                            }
                        }
                    }
                }
            }
        }
    }
    let mut out: Vec<_> = best
        .iter()
        .flatten()
        .filter_map(|(first, _)| {
            let mut fit = *first;
            for _ in 0..3 {
                fit = Fit::new(&matched(&fit, page, seen, 1.0))?;
            }
            let pairs = matched(&fit, page, seen, 1.0);
            (pairs.len() >= MIN_MARKS && fit.plausible()).then_some((fit, pairs))
        })
        .collect();
    out.sort_by_key(|c| std::cmp::Reverse(c.1.len()));
    out
}

fn code(v: &View, l: &Layout, fit: &Fit) -> Option<u32> {
    let mut found = l.codes().into_iter().filter_map(|(x0, y0)| {
        let mut bits = Vec::with_capacity(CODE.0 * CODE.1);
        for i in 0..CODE.0 * CODE.1 {
            let (cx, cy) = (x0 + ((i % CODE.0) as f64 + 0.5) * CELL, y0 + ((i / CODE.0) as f64 + 0.5) * CELL);
            let spots = (0..25).map(|s| (cx + (s % 5) as f64 * 0.3 - 0.6, cy + (s / 5) as f64 * 0.3 - 0.6));
            let ink = spots.map(|p| v.at(&v.ink, fit.to(p))).sum::<Option<f64>>()? / 25.0;
            if (0.4..0.6).contains(&ink) {
                return None;
            }
            bits.push(ink > 0.5);
        }
        testpage::read_code(&bits)
    });
    let first = found.next()?;
    found.all(|other| other == first).then_some(first)
}

// ---- Sides ----

/// A side of the printed page in the scan: middle, unit vector outwards, unit vector along it.
struct Border {
    middle: Point,
    out: Point,
    along: Point,
    length: f64,
    /// Scale along the side and away from it.
    stretch: f64,
    squeeze: f64,
}

fn border(side: Side, l: &Layout, fit: &Fit) -> Border {
    let [sx, sy] = fit.scale();
    let (ex, ey) = ((fit.a / sx, fit.c / sx), (fit.b / sy, fit.d / sy));
    let minus = |p: Point| (-p.0, -p.1);
    let (w, h) = (l.width, l.height);
    let (at, out, along, length, stretch, squeeze) = match side {
        Side::Left => ((0.0, h / 2.0), minus(ex), ey, h, sy, sx),
        Side::Right => ((w, h / 2.0), ex, ey, h, sy, sx),
        Side::Top => ((w / 2.0, 0.0), minus(ey), ex, w, sx, sy),
        Side::Bottom => ((w / 2.0, h), ey, ex, w, sx, sy),
    };
    Border { middle: fit.to(at), out, along, length, stretch, squeeze }
}

impl Border {
    /// `o` outwards from the page's edge, `p` along it.
    fn at(&self, o: f64, p: f64) -> Point {
        (self.middle.0 + self.out.0 * o + self.along.0 * p, self.middle.1 + self.out.1 * o + self.along.1 * p)
    }
}

const FINE: f64 = 0.05;
/// Past this the bar is too short to tell; `SCALE_LENGTH` then stands for "this much or more".
const SCALE_READS: f64 = 10.0;

/// Walks one edge scale outwards until its bar ends.
fn read_scale(v: &View, b: &Border, p: f64) -> Loss {
    let contrast = |d: f64| {
        let mean = |from: f64| (0..5).map(|i| v.at(&v.grey, b.at(-d, p + from + i as f64 * 0.2))).sum::<Option<f64>>().map(|s| s / 5.0);
        // The side without ticks: the lid may be as dark as the bar once the paper ends.
        Some((mean(-2.8)? - mean(-0.4)?) / v.depth)
    };
    // Dust can break the bar or hide the paper beside it, so what counts is the outermost solid stretch.
    let (mut end, mut from, mut d) = (f64::INFINITY, None, SCALE_LENGTH - 0.5);
    while d > -2.0 {
        let Some(c) = contrast(d) else {
            return if end - d > 0.3 && end < SCALE_READS { Loss::Seen(end.max(0.0)) } else { Loss::AtMost(end.max(0.0)) };
        };
        if c > 0.5 {
            if *from.get_or_insert(d) - d > 0.4 {
                end = d;
            }
        } else {
            from = None;
        }
        d -= FINE;
    }
    Loss::Seen(if end > SCALE_READS { SCALE_LENGTH } else { end.max(0.0) })
}

fn worst(a: Loss, b: Loss) -> Loss {
    match (a, b) {
        (Loss::Seen(a), Loss::Seen(b)) => Loss::Seen(a.max(b)),
        (Loss::AtMost(a), Loss::AtMost(b)) => Loss::AtMost(a.max(b)),
        (Loss::Seen(s), Loss::AtMost(m)) | (Loss::AtMost(m), Loss::Seen(s)) => {
            if s >= m { Loss::Seen(s) } else { Loss::AtMost(m) }
        }
    }
}

struct Edge {
    gap: f64,
    /// Radians: how the edge leans along `along`.
    lean: f64,
    /// Contrast, and how much of the sheet it runs along.
    strength: f64,
}

/// Grey levels. A fainter line is real but cannot be placed well.
const MIN_EDGE: f64 = 1.5;

/// A paper edge is one straight line, brighter, darker or shadowed, along most of the side.
fn paper_edge(v: &View, l: &Layout, b: &Border, side: Side) -> Option<Edge> {
    // Inside the page the search stops before the targets.
    let inside = 12.5 * b.squeeze;
    const STEP: f64 = 0.1;
    const NEAR: usize = 8;
    let outside = 95.0;
    let count = ((outside + inside) / STEP) as usize;
    let scales = l.scales_at(b.length).map(|s| (s - b.length / 2.0) * b.stretch);
    let half = b.length * b.stretch / 2.0 - 5.0;
    // One profile across the edge every 3 mm, each the mean of 2.5 mm along it.
    let mut profiles: Vec<(f64, Vec<f64>)> = Vec::new();
    let mut p = -half;
    while p <= half {
        if scales.iter().all(|s| (p - s).abs() > 8.5) {
            let line = (0..count)
                .map(|i| {
                    let o = i as f64 * STEP - inside;
                    // The glass's own edge can show at the very border of a scan.
                    let clear = |q: Point| q.0 > 0.6 && q.1 > 0.6 && q.0 < v.w as f64 / v.k - 0.6 && q.1 < v.h as f64 / v.k - 0.6;
                    let spots = (0..6).map(|s| b.at(o, p + s as f64 * 0.5 - 1.25));
                    spots.map(|q| v.at(&v.grey, q).filter(|_| clear(q))).sum::<Option<f64>>().map_or(f64::NAN, |s| s / 6.0)
                })
                .collect();
            profiles.push((p, line));
        }
        p += 3.0;
    }
    let needed = (profiles.len() * 7 / 10).max(6);
    let mean = |line: &[f64]| line.iter().sum::<f64>() / line.len() as f64;
    let step = |line: &[f64], i: usize| mean(&line[i..i + NEAR]) - mean(&line[i - NEAR..i]);
    let shade = |line: &[f64], i: usize| (mean(&line[i - 12..i - 5]) + mean(&line[i + 5..i + 12])) / 2.0 - mean(&line[i - 2..i + 2]);
    let kinds: [&dyn Fn(&[f64], usize) -> f64; 2] = [&step, &shade];

    let mut best: Option<(f64, f64, f64, usize)> = None;
    for (kind, response) in kinds.iter().enumerate() {
        let mut marks: Vec<(f64, Vec<f64>)> = Vec::new();
        for (p, line) in &profiles {
            let raw: Vec<f64> = (0..count).map(|i| if i < 12 || i + 12 > count { f64::NAN } else { response(line, i) }).collect();
            let mut size: Vec<f64> = raw.iter().filter(|r| !r.is_nan()).map(|r| r.abs()).collect();
            if size.len() < 15 {
                continue;
            }
            let middle = size.len() / 2;
            let noise = (*size.select_nth_unstable_by(middle, f64::total_cmp).1 * 1.5).max(0.5);
            marks.push((*p, raw.iter().map(|r| (r / noise).clamp(-4.0, 4.0)).collect()));
        }
        let score = |o: f64, lean: f64| {
            let (mut sum, mut n, mut up, mut down) = (0.0, 0, 0, 0);
            for (p, z) in &marks {
                let i = ((o + lean * p + inside) / STEP).round();
                if let Some(z) = z.get(i.max(0.0) as usize).filter(|z| !z.is_nan()) {
                    sum += z;
                    n += 1;
                    up += (*z > 1.0) as usize;
                    down += (*z < -1.0) as usize;
                }
            }
            if n < needed || up.max(down) * 10 < n * 7 { 0.0 } else { (sum / n as f64).abs() }
        };
        // From the page outwards: the first line is the paper, anything after it belongs to the scanner.
        let mut first: Option<f64> = None;
        for i in 0..count {
            let o = i as f64 * STEP - inside;
            if first.is_some_and(|f| o > f + 1.5) {
                break;
            }
            for t in -15..=15 {
                let lean = (t as f64 * 0.1).to_radians();
                let s = score(o, lean);
                if s > 1.8 {
                    first.get_or_insert(o);
                    let better = best.is_none_or(|(was, at, _, k)| if k == kind { s > was } else { o < at - 1.5 || (o < at + 1.5 && s > was) });
                    if better {
                        best = Some((s, o, lean, kind));
                    }
                }
            }
        }
    }
    let (_, o, lean, kind) = best?;
    // Then in place, on the plain response of all profiles together.
    let total = |o: f64, lean: f64| {
        let (mut sum, mut n) = (0.0, 0);
        for (p, line) in &profiles {
            let i = ((o + lean * p + inside) / STEP).round() as usize;
            if i >= 12 && i + 12 <= count {
                let r = kinds[kind](line, i);
                if !r.is_nan() {
                    sum += r.clamp(-60.0, 60.0);
                    n += 1;
                }
            }
        }
        if n < needed { 0.0 } else { (sum / n as f64).abs() }
    };
    let mut top = (0.0, o, lean);
    for (reach, turn) in [(0.1, 0.06f64), (0.02, 0.01)] {
        let (_, o, lean) = top;
        for i in -10..=10 {
            for t in -10..=10 {
                let (o, lean) = (o + i as f64 * reach, lean + (t as f64 * turn).to_radians());
                let s = total(o, lean);
                if s > top.0 {
                    top = (s, o, lean);
                }
            }
        }
    }
    let (contrast, o, lean) = top;
    if contrast < MIN_EDGE {
        return None;
    }
    // The paper ends where the profile first leaves the paper's own level. A shadow and a bright lid
    // partly cancel out in a soft scan, so half way would be too late.
    let profile: Vec<f64> = (-20..=20)
        .map(|r| {
            let mut seen: Vec<f64> = profiles
                .iter()
                .filter_map(|(p, line)| line.get(((o + lean * p + inside) / STEP + r as f64).round().max(0.0) as usize).copied())
                .filter(|v| !v.is_nan())
                .collect();
            let middle = seen.len() / 2;
            if seen.is_empty() { f64::NAN } else { *seen.select_nth_unstable_by(middle, f64::total_cmp).1 }
        })
        .collect();
    let paper = mean(&profile[..9]);
    let far = profile[8..33].iter().filter(|v| !v.is_nan()).map(|v| (v - paper).abs()).fold(0.0, f64::max);
    let leaves = (far * 0.15).max(4.0 * profile[..9].iter().map(|v| (v - paper).abs()).sum::<f64>() / 9.0).min(far * 0.7);
    let i = (8..33).find(|&i| (profile[i] - paper).abs() >= leaves)?;
    let (before, here) = ((profile[i - 1] - paper).abs(), (profile[i] - paper).abs());
    let part = if here > before { ((leaves - before) / (here - before)).clamp(0.0, 1.0) } else { 1.0 };
    let gap = o + (i as f64 - 21.0 + part) * STEP;
    // Clockwise is positive, and the paper leaning one way is the print leaning the other.
    let hand = if matches!(side, Side::Left | Side::Bottom) { -1.0 } else { 1.0 };
    Some(Edge { gap, lean: lean * hand, strength: contrast.min(10.0) * b.length })
}

// ---- Putting it together ----

pub fn measure(scan: &Scan, expected: &Expected) -> Result<Measurement, Unmeasured> {
    let v = View::new(scan)?;
    let l = &expected.layout;
    let targets = l.targets();
    let (seen, size) = rings(&v);
    let found = candidates(&targets, &seen, size);
    let most = found.first().ok_or(Unmeasured::NoMarks)?.1.len();
    let mut read = found.iter().filter(|c| c.1.len() + 1 >= most).filter_map(|c| Some((c, code(&v, l, &c.0)?)));
    let ((fit, pairs), id) = read.next().ok_or(Unmeasured::Code)?;
    if id != expected.id {
        return Err(Unmeasured::OtherPage(id));
    }
    let residual = pairs.iter().map(|(p, q)| (fit.to(*p).0 - q.0).hypot(fit.to(*p).1 - q.1)).fold(0.0, f64::max);
    if residual > 0.6 {
        return Err(Unmeasured::Distorted);
    }

    let borders = SIDES.map(|s| border(s, l, fit));
    let lost = std::array::from_fn(|i| {
        let b = &borders[i];
        let [p, q] = l.scales_at(b.length).map(|s| read_scale(&v, b, (s - b.length / 2.0) * b.stretch));
        worst(p, q)
    });
    // Turned to the glass and with an end outside it: the sheet lies across the glass, or the page across its sheet.
    let turned = (fit.turn() / 90.0).round() as i64 % 2 != 0;
    let unseen = |i: usize| lost[i] == Loss::AtMost(f64::INFINITY);
    let across = turned == (v.h > v.w) && (unseen(2) || unseen(3));
    let mut edges: [Option<Edge>; 4] = std::array::from_fn(|i| {
        paper_edge(&v, l, &borders[i], SIDES[i])
    });
    // A sheet is a rectangle: an edge that leans another way than the others was a mistake.
    let agree = |a: &Edge, b: &Edge| (a.lean - b.lean).abs() < 0.3f64.to_radians();
    let votes = |e: &Edge| edges.iter().flatten().filter(|o| agree(e, o)).map(|o| o.strength).sum::<f64>();
    let lean = edges.iter().flatten().max_by(|a, b| votes(a).total_cmp(&votes(b))).map(|e| Edge { ..*e });
    if let Some(lean) = lean {
        for e in &mut edges {
            e.take_if(|e| !agree(e, &lean));
        }
    }
    let gap = [0, 1, 2, 3].map(|i| edges[i].as_ref().map(|e| e.gap));
    let scale = fit.scale();
    let sizes = [l.width, l.height];
    let paper = [0, 1].map(|a| Some(gap[a * 2]? + gap[a * 2 + 1]? + sizes[a] * scale[a]));
    let near = |seen: f64, size: f64| (seen - size).abs() <= (size * 0.012).max(1.5);
    let square = near(sizes[0], sizes[1]);
    let sideways = !square && (paper[0].is_some_and(|w| near(w, sizes[1])) || paper[1].is_some_and(|h| near(h, sizes[0])));
    if !sideways {
        if across {
            return Err(Unmeasured::Across);
        }
        for a in 0..2 {
            if let Some(size) = paper[a].filter(|s| !near(*s, sizes[a])) {
                return Err(Unmeasured::PaperSize(size, sizes[a]));
            }
        }
    }
    let (mut sum, mut weight) = (0.0, 0.0);
    for (e, b) in edges.iter().zip(&borders).filter_map(|(e, b)| Some((e.as_ref()?, b))) {
        sum += e.lean * b.length;
        weight += b.length;
    }
    Ok(Measurement {
        scale: scale.map(|s| s * 100.0),
        size: sizes,
        mirrored: fit.mirrored(),
        sideways,
        gap,
        skew: (weight > 0.0).then(|| (sum / weight).to_degrees()),
        lost,
        placed: fit.turn().rem_euclid(360.0),
    })
}

/// How far the page moved on its paper, to the right or down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shift {
    pub mm: f64,
    /// Both edges of the paper showed, so a change of size does not pass for a move. Only this is good to half a millimetre.
    pub both: bool,
    /// What the measured size alone could explain.
    pub slack: f64,
}

impl Measurement {
    pub fn moved(&self, across: bool) -> Option<Shift> {
        let (i, a) = if across { (0, 0) } else { (2, 1) };
        let one = |mm: f64| Shift { mm, both: false, slack: self.size[a] * (self.scale[a] - 100.0).abs() / 200.0 };
        match (self.gap[i], self.gap[i + 1]) {
            (Some(a), Some(b)) => Some(Shift { mm: (a - b) / 2.0, both: true, slack: 0.0 }),
            (Some(a), None) => Some(one(a)),
            (None, Some(b)) => Some(one(-b)),
            (None, None) => None,
        }
    }

    /// A second scan of the same sheet, moved on the glass, fills in what the first did not show.
    pub fn join(&self, other: &Measurement) -> Result<Measurement, Unmeasured> {
        let far = |a: f64, b: f64, by: f64| (a - b).abs() > by;
        let scales = far(self.scale[0], other.scale[0], 0.6) || far(self.scale[1], other.scale[1], 0.6);
        let gaps = self.gap.iter().zip(&other.gap).any(|(a, b)| matches!((a, b), (Some(a), Some(b)) if far(*a, *b, 0.8)));
        if scales || gaps || self.mirrored != other.mirrored || self.sideways != other.sideways {
            return Err(Unmeasured::ScansDisagree);
        }
        let mut out = self.clone();
        for i in 0..4 {
            out.gap[i] = self.gap[i].or(other.gap[i]);
            out.lost[i] = match (self.lost[i], other.lost[i]) {
                (Loss::Seen(a), Loss::Seen(b)) => Loss::Seen(a.max(b)),
                (Loss::Seen(a), _) | (_, Loss::Seen(a)) => Loss::Seen(a),
                (Loss::AtMost(a), Loss::AtMost(b)) => Loss::AtMost(a.min(b)),
            };
        }
        out.scale = [0, 1].map(|a| (self.scale[a] + other.scale[a]) / 2.0);
        out.skew = self.skew.or(other.skew);
        Ok(out)
    }

    pub fn judge(&self, expected: &Expected) -> Verdict {
        let mut wrong = Vec::new();
        if self.mirrored {
            wrong.push(Problem::Mirrored);
        }
        if self.sideways {
            wrong.push(Problem::Sideways);
        }
        let [x, y] = self.scale;
        let resized = (x - 100.0).abs() > SCALE_LIMIT || (y - 100.0).abs() > SCALE_LIMIT || (x - y).abs() > SCALE_LIMIT;
        if resized {
            wrong.push(Problem::Scale(x, y));
        }
        let moves = [self.moved(true), self.moved(false)];
        // With one edge, a page of another size cannot be told from one that moved.
        let shown = moves.map(|m| m.filter(|m| !self.sideways && (!resized || m.both)));
        if shown.iter().flatten().any(|m| m.mm.abs() - m.slack > POSITION_LIMIT) {
            let [x, y] = shown.map(|m| m.map_or(0.0, |m| m.mm));
            wrong.push(Problem::Moved(x, y));
        }
        if let Some(skew) = self.skew.filter(|s| s.abs() > SKEW_LIMIT) {
            wrong.push(Problem::Skewed(skew));
        }
        let mut unseen = Vec::new();
        for (i, side) in SIDES.into_iter().enumerate() {
            let limit = expected.margins[i] + LOSS_LIMIT;
            match self.lost[i] {
                Loss::Seen(mm) if mm > limit => wrong.push(Problem::Lost(side, mm)),
                Loss::AtMost(mm) if mm > limit => unseen.push(side),
                _ => {}
            }
        }
        if !wrong.is_empty() {
            Verdict::Wrong(wrong)
        } else if !unseen.is_empty() {
            Verdict::Incomplete(unseen)
        } else if moves.iter().any(|m| m.is_none_or(|m| !m.both)) {
            Verdict::VerifiedExceptPosition
        } else {
            Verdict::Verified
        }
    }
}

/// One or more scans of the same sheet.
#[cfg(test)]
pub fn check(scans: &[Scan], expected: &Expected) -> Result<(Measurement, Verdict), Unmeasured> {
    let mut all: Option<Measurement> = None;
    for scan in scans {
        let one = measure(scan, expected)?;
        all = Some(match all {
            Some(before) => before.join(&one)?,
            None => one,
        });
    }
    let all = all.ok_or(Unmeasured::Blank)?;
    let verdict = all.judge(expected);
    Ok((all, verdict))
}

// ---- Texts ----

/// In halves, because nothing here is measured any finer.
pub fn number(v: f64) -> String {
    let half = (v * 2.0).round() / 2.0;
    if half.fract() == 0.0 { format!("{half:.0}") } else { format!("{half:.1}").replace('.', ",") }
}

pub fn moved_text(x: f64, y: f64) -> String {
    let part = |v: f64, plus: &str, minus: &str| (v.abs() >= 0.25).then(|| format!("{} mm para {}", number(v.abs()), if v > 0.0 { plus } else { minus }));
    [part(x, "a direita", "a esquerda"), part(y, "baixo", "cima")].into_iter().flatten().collect::<Vec<_>>().join(" e ")
}

impl Side {
    pub fn text(self) -> &'static str {
        match self {
            Side::Left => "esquerda",
            Side::Right => "direita",
            Side::Top => "em cima",
            Side::Bottom => "embaixo",
        }
    }
}

impl Problem {
    pub fn text(&self) -> String {
        match self {
            Problem::Mirrored => "A página saiu espelhada.".into(),
            Problem::Sideways => "A página saiu deitada no papel.".into(),
            Problem::Scale(x, y) if (x - y).abs() > SCALE_LIMIT => {
                format!("A página saiu deformada: {}% na largura e {}% na altura.", number(*x), number(*y))
            }
            Problem::Scale(x, y) => {
                let mean = (x + y) / 2.0;
                format!("A página saiu {}: {}% do tamanho.", if mean < 100.0 { "menor" } else { "maior" }, number(mean))
            }
            Problem::Moved(x, y) => format!("A página saiu fora do lugar: cerca de {}.", moved_text(*x, *y)),
            Problem::Skewed(d) => format!("A página saiu torta no papel: cerca de {} graus.", number(d.abs())),
            Problem::Lost(side, mm) if *mm >= SCALE_LENGTH => format!("Faltam mais de 10 mm da página ({}).", side.text()),
            Problem::Lost(side, mm) => format!("Faltam {} mm da página ({}).", number(*mm), side.text()),
        }
    }
}

impl Unmeasured {
    pub fn text(&self) -> String {
        match self {
            Unmeasured::Resolution => "A resolução da imagem não confere. Escaneie de novo em 300 dpi.".into(),
            Unmeasured::Blank => "O scanner não viu nada impresso. Veja se o lado impresso está para baixo, no vidro.".into(),
            Unmeasured::NoMarks => "Não achei as marcas da folha de teste. Veja se é a folha certa e se a tampa está fechada.".into(),
            Unmeasured::Code => "Achei as marcas, mas não consegui ler o código da folha. Limpe o vidro e escaneie de novo.".into(),
            Unmeasured::OtherPage(id) => format!("Esta é a folha de outro teste ({}).", testpage::id_text(*id)),
            Unmeasured::Distorted => "A imagem saiu deformada. Deixe a folha bem lisa e não mexa nela enquanto escaneia.".into(),
            Unmeasured::Across => "O desenho está deitado no vidro.".into(),
            Unmeasured::PaperSize(seen, wanted) => {
                format!("O papel mede {} mm onde devia ter {} mm. Veja se o papel na impressora é o que você escolheu.", number(*seen), number(*wanted))
            }
            Unmeasured::ScansDisagree => "Esta imagem não combina com a anterior. Escaneie de novo a mesma folha de teste.".into(),
        }
    }
}
