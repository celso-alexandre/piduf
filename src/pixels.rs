//! Finished page images: the sheet drawn at the printer's resolution, in the format its queue passes on untouched.
//! Any `Err` from `plan` or `write` means the PDF path must be used.
use crate::cups::{self, Attrs};
use crate::pdf::{Document, Picture};
use crate::sheet::{self, Checked, Halt, Watch};
use std::ffi::{CStr, c_char, c_int};
use std::fs::File;
use std::hash::{DefaultHasher, Hasher};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

unsafe extern "C" {
    // Points to a pwg_media_t, whose first field is the standard name.
    fn pwgMediaForSize(width: c_int, length: c_int) -> *const *const c_char;
}

static MEDIA: Mutex<()> = Mutex::new(());

const BAND_BYTES: usize = 64 << 20;
const MAX_PAGE_PIXELS: usize = 130_000_000;

/// How far a job may go as page images. Beyond it, CUPS draws the PDF while the printer works, as it always did.
#[derive(Clone, Copy)]
struct Limits<'a> {
    /// The file exists twice for a moment: here and in the CUPS queue.
    bytes: u64,
    time: Duration,
    now: &'a dyn Fn() -> Instant,
}

const LIMITS: Limits = Limits { bytes: 2 << 30, time: Duration::from_secs(15 * 60), now: &Instant::now };
const PWG_HEADER: usize = 1796;
const URF_HEADER: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Format {
    Urf,
    Pwg,
}

impl Format {
    pub fn mime(self) -> &'static str {
        match self {
            Format::Urf => "image/urf",
            Format::Pwg => "image/pwg-raster",
        }
    }
    pub fn extension(self) -> &'static str {
        match self {
            Format::Urf => "urf",
            Format::Pwg => "pwg",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sides {
    One,
    LongEdge,
    ShortEdge,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    pub format: Format,
    pub width: usize,
    pub height: usize,
    pub dpi: (u32, u32),
    /// sGrey when set, sRGB otherwise. Always 8 bits.
    pub grey: bool,
    pub sides: Sides,
    /// What the printer wants done to the back of the paper: mirror across, mirror down.
    pub back: (bool, bool),
    pub paper: (f64, f64),
    /// Standard names, such as iso_a4_210x297mm and photographic-glossy.
    pub media: String,
    pub media_type: String,
}

impl Spec {
    /// Changes when anything about the drawing does.
    pub fn name(&self) -> String {
        let mut hash = DefaultHasher::new();
        hash.write(format!("{self:?}").as_bytes());
        format!("{:016x}", hash.finish())
    }
    fn channels(&self) -> usize {
        if self.grey { 1 } else { 3 }
    }
    fn flips(&self, sheet: usize) -> (bool, bool) {
        if self.sides != Sides::One && sheet % 2 == 1 { self.back } else { (false, false) }
    }
}

/// Decides from the queue's own PPD whether it takes page images, and which kind.
pub fn plan(ppd: &str, paper: (f64, f64), options: &[(String, String)]) -> Result<Spec, String> {
    let option = |k: &str| options.iter().find(|o| o.0 == k).map(|o| o.1.as_str());
    let line = |start: String| ppd.lines().find_map(|l| l.strip_prefix(&start).map(|r| r.trim().trim_matches('"').to_string()));
    let passes = |mime: &str| {
        ppd.lines().filter_map(|l| l.strip_prefix("*cupsFilter2:")).any(|l| matches!(l.trim().trim_matches('"').split_whitespace().collect::<Vec<_>>()[..], [a, b, _, "-"] if a == mime && b == mime))
    };
    let format = [Format::Urf, Format::Pwg].into_iter().find(|f| passes(f.mime())).ok_or("a fila não aceita páginas prontas")?;
    if option("number-up").is_some_and(|n| n != "1") {
        return Err("mais de uma página por folha".into());
    }

    let quality = match option("print-quality") {
        Some("3") => "Draft".to_string(),
        Some("4") => "Normal".to_string(),
        Some("5") => "High".to_string(),
        Some(_) => return Err("qualidade desconhecida".into()),
        None => line("*DefaultcupsPrintQuality:".into()).unwrap_or_default(),
    };
    let resolution = line(format!("*cupsPrintQuality {quality}:")).ok_or("a fila não informou a resolução")?;
    let inside = resolution.split_once("HWResolution[").and_then(|(_, r)| r.split_once(']')).map_or("", |(r, _)| r);
    let [x, y] = inside.split_whitespace().filter_map(|n| n.parse().ok()).collect::<Vec<u32>>()[..] else { return Err("a fila não informou a resolução".into()) };
    if !(72..=2400).contains(&x) || !(72..=2400).contains(&y) {
        return Err("resolução fora do comum".into());
    }
    // URF holds a single resolution; CUPS repeats rows to square it, here they are drawn.
    let dpi = if format == Format::Urf { (x.max(y), x.max(y)) } else { (x, y) };

    let model = option("ColorModel").map(str::to_string).or_else(|| line("*DefaultColorModel:".into())).unwrap_or_default();
    let colour = line(format!("*ColorModel {model}:")).ok_or("a fila não informou as cores")?;
    let grey = match (colour.contains("cupsBitsPerColor 8/"), colour.contains("cupsColorSpace 19/"), colour.contains("cupsColorSpace 18/")) {
        (true, true, _) => false,
        (true, _, true) => true,
        _ => return Err("cor que não é sRGB nem cinza de 8 bits".into()),
    };

    let sides = match option("sides") {
        None | Some("one-sided") => Sides::One,
        Some("two-sided-long-edge") => Sides::LongEdge,
        Some("two-sided-short-edge") => Sides::ShortEdge,
        Some(_) => return Err("frente e verso desconhecido".into()),
    };
    let short = sides == Sides::ShortEdge;
    let back = match (sides, line("*cupsBackSide:".into()).as_deref()) {
        (Sides::One, _) | (_, Some("Normal")) => (false, false),
        (_, Some("Rotated")) => (!short, !short),
        (_, Some("ManualTumble")) => (short, short),
        (_, Some("Flipped")) => (short, !short),
        _ => return Err("a fila não informou como imprime o verso".into()),
    };

    let pixels = |points: f64, dpi: u32| (points * dpi as f64 / 72.0).round() as usize;
    let (width, height) = (pixels(paper.0, dpi.0), pixels(paper.1, dpi.1));
    if width == 0 || height == 0 || width.saturating_mul(height) > MAX_PAGE_PIXELS {
        return Err("folha grande demais nesta resolução".into());
    }
    let media_type = dashed(option("MediaType").unwrap_or_default());
    Ok(Spec { format, width, height, dpi, grey, sides, back, paper, media: media_name(paper), media_type })
}

/// PhotographicGlossy to photographic-glossy: the PPD's spelling back to the printer's.
fn dashed(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_uppercase() && !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

fn media_name(paper: (f64, f64)) -> String {
    let size = |points: f64| (points * 2540.0 / 72.0).round() as c_int;
    let _guard = MEDIA.lock().unwrap_or_else(PoisonError::into_inner);
    unsafe {
        let found = pwgMediaForSize(size(paper.0), size(paper.1));
        if found.is_null() || (*found).is_null() { String::new() } else { CStr::from_ptr(*found).to_string_lossy().into_owned() }
    }
}

/// Copies are pages in the file: CUPS does not pass their number on with page images.
pub fn job_options(options: &[(String, String)]) -> Vec<(String, String)> {
    options.iter().map(|(k, v)| (k.clone(), if k == "copies" { "1".into() } else { v.clone() })).collect()
}

fn header(spec: &Spec) -> Vec<u8> {
    let bits = 8 * spec.channels() as u32;
    let duplex = spec.sides != Sides::One;
    let tumble = spec.sides == Sides::ShortEdge;
    match spec.format {
        Format::Urf => {
            // Quality, media type and tray stay zero, "as the job says", like CUPS writes them.
            let mut h = vec![0; URF_HEADER];
            h[0] = bits as u8;
            h[1] = !spec.grey as u8;
            h[2] = if tumble { 2 } else { 1 + 2 * duplex as u8 };
            h[12..16].copy_from_slice(&(spec.width as u32).to_be_bytes());
            h[16..20].copy_from_slice(&(spec.height as u32).to_be_bytes());
            h[20..24].copy_from_slice(&spec.dpi.0.to_be_bytes());
            h
        }
        Format::Pwg => {
            let mut h = vec![0; PWG_HEADER];
            let mut text = |at: usize, s: &str| {
                let s = &s.as_bytes()[..s.len().min(63)];
                h[at..at + s.len()].copy_from_slice(s);
            };
            text(0, "PwgRaster");
            text(128, &spec.media_type);
            text(1732, &spec.media);
            let mut int = |at: usize, v: u32| h[at..at + 4].copy_from_slice(&v.to_be_bytes());
            let turn = |flip: bool| if flip { u32::MAX } else { 1 };
            for (at, v) in [
                (272, duplex as u32),
                (276, spec.dpi.0),
                (280, spec.dpi.1),
                (340, 1),
                (352, spec.paper.0.round() as u32),
                (356, spec.paper.1.round() as u32),
                (368, tumble as u32),
                (372, spec.width as u32),
                (376, spec.height as u32),
                (384, 8),
                (388, bits),
                (392, (spec.width * spec.channels()) as u32),
                (400, if spec.grey { 18 } else { 19 }),
                (420, spec.channels() as u32),
                (456, turn(spec.back.0)),
                (460, turn(spec.back.1)),
                (480, 0xff_ffff),
            ] {
                int(at, v);
            }
            h
        }
    }
}

fn start(format: Format) -> &'static [u8] {
    match format {
        // The page count that follows may be zero, "unknown", which is what CUPS sends.
        Format::Urf => b"UNIRAST\0\0\0\0\0",
        Format::Pwg => b"RaS2",
    }
}

fn pack(row: &[u8], bpp: usize, out: &mut Vec<u8>) {
    let n = row.len() / bpp;
    let at = |i: usize| &row[i * bpp..(i + 1) * bpp];
    let mut i = 0;
    while i < n {
        let mut run = 1;
        while run < 128 && i + run < n && at(i + run) == at(i) {
            run += 1;
        }
        if run > 1 || i + 1 == n {
            out.push(run as u8 - 1);
            out.extend_from_slice(at(i));
            i += run;
            continue;
        }
        let from = i;
        i += 1;
        while i < n && i - from < 128 && !(i + 1 < n && at(i) == at(i + 1)) {
            i += 1;
        }
        if i - from == 1 {
            out.push(0);
        } else {
            out.push((257 - (i - from)) as u8);
        }
        out.extend_from_slice(&row[from * bpp..i * bpp]);
    }
}

struct Encoder<'a, W: Write> {
    out: &'a mut W,
    bpp: usize,
    row: Vec<u8>,
    times: usize,
    packed: Vec<u8>,
    hash: DefaultHasher,
}

impl<W: Write> Encoder<'_, W> {
    fn push(&mut self, row: &[u8]) -> io::Result<()> {
        self.hash.write(row);
        if self.times > 0 && self.times < 256 && self.row == row {
            self.times += 1;
            return Ok(());
        }
        self.flush()?;
        self.row.clear();
        self.row.extend_from_slice(row);
        self.times = 1;
        Ok(())
    }
    fn flush(&mut self) -> io::Result<()> {
        if self.times > 0 {
            self.packed.clear();
            self.packed.push((self.times - 1) as u8);
            pack(&self.row, self.bpp, &mut self.packed);
            self.out.write_all(&self.packed)?;
        }
        self.times = 0;
        Ok(())
    }
}

/// A finished file and what was drawn into it. Only `write` makes one, after reading it back.
#[derive(Debug)]
pub struct Ready {
    path: PathBuf,
    pub spec: Spec,
    copies: usize,
    bytes: u64,
    /// One of each sheet: where it starts, and its pixels as a number.
    sheets: Vec<(u64, u64)>,
}

/// Draws every sheet, repeats them for the copies, then reads the file back and compares.
/// `Halt::Wrong` means the PDF path must be used. `draw` and `read` follow the two passes.
pub fn write(sheet: &Checked, spec: Spec, copies: usize, out: &Path, drawing: &Watch, reading: &Watch) -> Result<Ready, Halt> {
    write_within(LIMITS, sheet, spec, copies, out, drawing, reading)
}

fn write_within(limits: Limits, sheet: &Checked, spec: Spec, copies: usize, out: &Path, drawing: &Watch, reading: &Watch) -> Result<Ready, Halt> {
    let ready = draw(limits, &sheet::open(sheet.path())?, spec, copies, out, drawing).and_then(|r| check(&r, reading).map(|_| r));
    if ready.is_err() {
        let _ = std::fs::remove_file(out);
    }
    ready
}

/// The rows of a sheet as they go into the file: in the printer's colours, turned the way its back wants.
fn rows(doc: &Document, spec: &Spec, sheet: usize, stopped: &dyn Fn() -> bool, mut each: impl FnMut(&[u8]) -> Result<(), Halt>) -> Result<(), Halt> {
    let bpp = spec.channels();
    let mut row = vec![255u8; spec.width * bpp];
    if sheet >= doc.sizes.len() {
        return (0..spec.height).try_for_each(|_| each(&row));
    }
    let (across, down) = spec.flips(sheet);
    let step = (BAND_BYTES / (spec.width * 4)).max(16);
    let mut done = 0;
    while done < spec.height {
        if stopped() {
            return Err(Halt::Cancelled);
        }
        let rows = step.min(spec.height - done);
        let from = if down { spec.height - done - rows } else { done };
        let band = doc
            .band(sheet, spec.dpi.0 as f64 / 72.0, spec.dpi.1 as f64 / 72.0, spec.width, from, rows)
            .ok_or_else(|| format!("não consegui desenhar a folha {}", sheet + 1))?;
        for y in 0..rows {
            let y = if down { rows - 1 - y } else { y };
            let source = band.data[y * spec.width * 4..(y + 1) * spec.width * 4].chunks_exact(4);
            if across { convert(source.rev(), &mut row, bpp) } else { convert(source, &mut row, bpp) }
            each(&row)?;
        }
        done += rows;
    }
    Ok(())
}

fn draw(limits: Limits, doc: &Document, spec: Spec, copies: usize, out: &Path, watch: &Watch) -> Result<Ready, Halt> {
    let disk = |e: io::Error| Halt::from(format!("não consegui gravar as páginas: {e}"));
    let too_big = || Err("impressão grande demais para mandar pronta".to_string().into());
    if doc.sizes.is_empty() || copies == 0 {
        return Err("nada para imprimir".to_string().into());
    }
    if doc.sizes.iter().any(|s| (s.0 - spec.paper.0).abs() > 1.0 || (s.1 - spec.paper.1).abs() > 1.0) {
        return Err("a folha não tem o tamanho do papel".to_string().into());
    }
    let begun = (limits.now)();
    let mut file = BufWriter::with_capacity(1 << 20, File::create(out).map_err(disk)?);
    file.write_all(start(spec.format)).map_err(disk)?;
    let first = start(spec.format).len() as u64;
    let head = header(&spec);
    let mut sheets = Vec::new();
    // Each copy starts on a front, so two-sided jobs get a white back when one is missing.
    let total = if spec.sides == Sides::One { doc.sizes.len() } else { doc.sizes.len().next_multiple_of(2) };
    for sheet in 0..total {
        watch.at((sheet + 1).min(doc.sizes.len()), doc.sizes.len())?;
        let at = file.stream_position().map_err(disk)?;
        file.write_all(&head).map_err(disk)?;
        let mut encoder = Encoder { out: &mut file, bpp: spec.channels(), row: Vec::new(), times: 0, packed: Vec::new(), hash: DefaultHasher::new() };
        rows(doc, &spec, sheet, watch.stopped, |row| encoder.push(row).map_err(disk))?;
        encoder.flush().map_err(disk)?;
        sheets.push((at, encoder.hash.finish()));
        let (used, drawn) = (file.stream_position().map_err(disk)? - first, sheet as u64 + 1);
        let spent = (limits.now)().duration_since(begun);
        if used.saturating_mul(copies as u64) > limits.bytes || (spent > limits.time && sheet + 1 < total) {
            return too_big();
        }
        // After a few sheets it is clear where a long job is going.
        if drawn >= 10 {
            let left = |v: u128| v * total as u128 / drawn as u128;
            if left(used as u128) * copies as u128 > limits.bytes as u128 * 5 / 4 || left(spent.as_millis()) > limits.time.as_millis() {
                return too_big();
            }
        }
    }
    file.flush().map_err(disk)?;
    let end = file.stream_position().map_err(disk)?;
    for _ in 1..copies {
        if (watch.stopped)() {
            return Err(Halt::Cancelled);
        }
        let mut again = File::open(out).map_err(disk)?;
        again.seek(SeekFrom::Start(first)).map_err(disk)?;
        io::copy(&mut again.take(end - first), &mut file).map_err(disk)?;
    }
    let bytes = file.stream_position().map_err(disk)?;
    file.flush().map_err(disk)?;
    Ok(Ready { path: out.to_path_buf(), spec, copies, bytes, sheets })
}

/// One sheet for the screen, drawn as `write` draws it, and its pixels as a number.
pub fn page(doc: &Document, spec: &Spec, sheet: usize, width: usize, stopped: &dyn Fn() -> bool) -> Result<(Picture, u64), Halt> {
    let mut small = Shrink::new(spec, sheet, width);
    let mut hash = DefaultHasher::new();
    rows(doc, spec, sheet, stopped, |row| {
        hash.write(row);
        small.push(row);
        Ok(())
    })?;
    Ok((small.picture, hash.finish()))
}

/// Averages rows of the file into a smaller picture, upright whatever the printer needs.
struct Shrink {
    width: usize,
    height: usize,
    bpp: usize,
    flips: (bool, bool),
    sums: Vec<u32>,
    rows: usize,
    y: usize,
    picture: Picture,
}

impl Shrink {
    fn new(spec: &Spec, sheet: usize, max_width: usize) -> Self {
        let (w, h) = (spec.width, spec.height);
        let square = spec.dpi.1 as f64 / spec.dpi.0 as f64;
        let width = max_width.clamp(1, w).min((w as f64 * square).round() as usize).max(1);
        let height = ((width as f64 * h as f64 / (w as f64 * square)).round() as usize).clamp(1, h);
        let picture = Picture { width, height, data: vec![255; width * height * 4] };
        Shrink { width: w, height: h, bpp: spec.channels(), flips: spec.flips(sheet), sums: vec![0; width * 3], rows: 0, y: 0, picture }
    }

    fn push(&mut self, row: &[u8]) {
        let (w, h, width, height) = (self.width, self.height, self.picture.width, self.picture.height);
        for (x, pixel) in row.chunks_exact(self.bpp).enumerate() {
            let to = (if self.flips.0 { w - 1 - x } else { x }) * width / w * 3;
            for c in 0..3 {
                self.sums[to + c] += pixel[if self.bpp == 1 { 0 } else { 2 - c }] as u32;
            }
        }
        self.rows += 1;
        let place = |y: usize| (if self.flips.1 { h - 1 - y } else { y }) * height / h;
        if self.y + 1 == h || place(self.y + 1) != place(self.y) {
            let line = &mut self.picture.data[place(self.y) * width * 4..][..width * 4];
            for (x, pixel) in line.chunks_exact_mut(4).enumerate() {
                let across = ((x + 1) * w).div_ceil(width) - (x * w).div_ceil(width);
                let n = (across * self.rows) as u32;
                for c in 0..3 {
                    pixel[c] = ((self.sums[x * 3 + c] + n / 2) / n) as u8;
                }
            }
            self.sums.fill(0);
            self.rows = 0;
        }
        self.y += 1;
    }
}

fn convert<'a>(source: impl Iterator<Item = &'a [u8]>, row: &mut [u8], bpp: usize) {
    for (from, to) in source.zip(row.chunks_exact_mut(bpp)) {
        if bpp == 1 {
            // Same weights as Picture::make_grey, so grey looks the same on screen.
            to[0] = ((from[0] as u32 * 29 + from[1] as u32 * 150 + from[2] as u32 * 77) >> 8) as u8;
        } else {
            to.copy_from_slice(&[from[2], from[1], from[0]]);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Head {
    pub width: usize,
    pub height: usize,
    pub dpi: (u32, u32),
    pub grey: bool,
    pub sides: Sides,
}

/// Strict reader: anything odd is an error, where libcups would clip or guess.
struct Reader<R: BufRead> {
    source: R,
    format: Format,
    head: Head,
    row: Vec<u8>,
    repeat: usize,
    left: usize,
}

fn broken<T>(_: T) -> String {
    "o arquivo de páginas está incompleto".into()
}

impl<R: BufRead> Reader<R> {
    fn new(mut source: R) -> Result<Self, String> {
        let mut magic = [0; 4];
        source.read_exact(&mut magic).map_err(broken)?;
        let format = match &magic {
            b"RaS2" => Format::Pwg,
            b"UNIR" => {
                let mut rest = [0; 8];
                source.read_exact(&mut rest).map_err(broken)?;
                if &rest[..4] != b"AST\0" {
                    return Err("isto não é um arquivo de páginas".into());
                }
                Format::Urf
            }
            _ => return Err("isto não é um arquivo de páginas".into()),
        };
        let head = Head { width: 0, height: 0, dpi: (0, 0), grey: false, sides: Sides::One };
        Ok(Reader { source, format, head, row: Vec::new(), repeat: 0, left: 0 })
    }

    fn next_page(&mut self) -> Result<Option<Head>, String> {
        if self.left > 0 || self.repeat > 0 {
            return Err("a página não acabou".into());
        }
        if self.source.fill_buf().map_err(broken)?.is_empty() {
            return Ok(None);
        }
        let mut h = vec![0; if self.format == Format::Urf { URF_HEADER } else { PWG_HEADER }];
        self.source.read_exact(&mut h).map_err(broken)?;
        let int = |at: usize| u32::from_be_bytes([h[at], h[at + 1], h[at + 2], h[at + 3]]);
        let wrong = || "o cabeçalho da página está errado".to_string();
        let (width, height, dpi, bits, space, sides) = match self.format {
            Format::Urf => (int(12), int(16), (int(20), int(20)), h[0] as u32, h[1] as u32 + 18, h[2] as u32),
            Format::Pwg => {
                let packed = int(384) == 8 && int(396) == 0 && int(392) as u64 == int(372) as u64 * int(388) as u64 / 8;
                if !h.starts_with(b"PwgRaster\0") || !packed {
                    return Err(wrong());
                }
                (int(372), int(376), (int(276), int(280)), int(388), int(400), if int(272) == 0 { 1 } else { 3 - (int(368) != 0) as u32 })
            }
        };
        let grey = match (bits, space) {
            (8, 18) => true,
            (24, 19) => false,
            _ => return Err(wrong()),
        };
        let sides = match sides {
            1 => Sides::One,
            2 => Sides::ShortEdge,
            3 => Sides::LongEdge,
            _ => return Err(wrong()),
        };
        let (width, height) = (width as usize, height as usize);
        if width == 0 || height == 0 || dpi.0 == 0 || dpi.1 == 0 || width.saturating_mul(height) > MAX_PAGE_PIXELS {
            return Err(wrong());
        }
        self.head = Head { width, height, dpi, grey, sides };
        self.row = vec![0; width * if grey { 1 } else { 3 }];
        self.left = height;
        Ok(Some(self.head))
    }

    fn byte(&mut self) -> Result<usize, String> {
        let mut b = [0];
        self.source.read_exact(&mut b).map_err(broken)?;
        Ok(b[0] as usize)
    }

    fn next_row(&mut self) -> Result<Option<&[u8]>, String> {
        if self.left == 0 {
            return Ok(None);
        }
        if self.repeat == 0 {
            self.repeat = self.byte()? + 1;
            if self.repeat > self.left {
                return Err("a página tem linhas demais".into());
            }
            let bpp = if self.head.grey { 1 } else { 3 };
            let mut at = 0;
            while at < self.row.len() {
                let code = self.byte()?;
                let end = match code {
                    128 => self.row.len(),
                    0..128 => at + (code + 1) * bpp,
                    _ => at + (257 - code) * bpp,
                };
                let part = self.row.get_mut(at..end).ok_or("uma linha passou da largura da página")?;
                if code == 128 {
                    part.fill(255);
                } else if code > 128 {
                    self.source.read_exact(part).map_err(broken)?;
                } else {
                    self.source.read_exact(&mut part[..bpp]).map_err(broken)?;
                    for i in bpp..part.len() {
                        part[i] = part[i - bpp];
                    }
                }
                at = end;
            }
        }
        self.repeat -= 1;
        self.left -= 1;
        Ok(Some(&self.row))
    }
}

/// Decodes the file and proves it holds the pixels, sizes and order that were drawn.
fn check(ready: &Ready, watch: &Watch) -> Result<(), Halt> {
    let spec = &ready.spec;
    let want = Head { width: spec.width, height: spec.height, dpi: spec.dpi, grey: spec.grey, sides: spec.sides };
    let mut reader = Reader::new(BufReader::with_capacity(1 << 20, File::open(&ready.path).map_err(broken)?))?;
    if reader.format != spec.format {
        return Err("o formato das páginas mudou".to_string().into());
    }
    let total = ready.sheets.len() * ready.copies;
    for i in 0..total {
        watch.at(i + 1, total)?;
        let sheet = i % ready.sheets.len();
        if reader.next_page()?.ok_or_else(|| "faltam páginas no arquivo".to_string())? != want {
            return Err(format!("a folha {} mudou de tamanho, cor ou lado", sheet + 1).into());
        }
        let mut hash = DefaultHasher::new();
        while let Some(row) = reader.next_row()? {
            hash.write(row);
        }
        if hash.finish() != ready.sheets[sheet].1 {
            return Err(format!("a folha {} não é igual à desenhada", sheet + 1).into());
        }
    }
    if reader.next_page()?.is_some() { Err("sobraram páginas no arquivo".to_string().into()) } else { Ok(()) }
}

impl Ready {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The pixels of a sheet as the number `page` gives.
    pub fn mark(&self, sheet: usize) -> Option<u64> {
        self.sheets.get(sheet).map(|s| s.1)
    }

    /// The sheet as it lands on the paper, taken from the file that goes to the printer.
    #[cfg(test)]
    pub fn preview(&self, sheet: usize, max_width: usize) -> Result<Picture, String> {
        let &(at, _) = self.sheets.get(sheet).ok_or("página não existe")?;
        let mut file = File::open(&self.path).map_err(broken)?;
        let mut lead = vec![0; start(self.spec.format).len()];
        file.read_exact(&mut lead).map_err(broken)?;
        file.seek(SeekFrom::Start(at)).map_err(broken)?;
        let mut reader = Reader::new(BufReader::with_capacity(1 << 20, lead.as_slice().chain(file)))?;
        reader.next_page()?.ok_or("página não existe")?;
        let mut small = Shrink::new(&self.spec, sheet, max_width);
        while let Some(row) = reader.next_row()? {
            small.push(row);
        }
        Ok(small.picture)
    }

    /// Asks CUPS which filters this queue would run on the file. Any at all would redraw the pages.
    pub fn rehearse(&self, ppd: &Path, options: &[(String, String)], watch: &Watch) -> Result<(), Halt> {
        match cups::filters(ppd, self.spec.format.mime(), options, watch)?.trim() {
            "" => Ok(()),
            some => Err(format!("o CUPS mudaria as páginas prontas, com {}", some.replace('\n', ", ")).into()),
        }
    }

    /// After queueing on hold: did CUPS take the file for what it is, whole?
    pub fn wrong_in_queue(&self, job: &Attrs) -> Option<String> {
        let kind = job.get("document-format-detected").or_else(|| job.get("document-format"));
        if kind.map(String::as_str) != Some(self.spec.format.mime()) {
            return Some(format!("formato: mandei {}, ficou {}", self.spec.format.mime(), kind.map_or("sem formato", String::as_str)));
        }
        let size = self.bytes.div_ceil(1024).to_string();
        (job.get("job-k-octets") != Some(&size)).then(|| format!("tamanho: mandei {size} KB, ficou {}", job.get("job-k-octets").map_or("sem tamanho", String::as_str)))
    }
}

#[cfg(test)]
#[path = "pixels_tests.rs"]
mod tests;
