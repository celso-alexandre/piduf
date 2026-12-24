//! Tells whether a JPEG ends before its picture does. Poppler leaves a hole there and says nothing.

pub struct Info {
    pub width: usize,
    pub height: usize,
    pub channels: usize,
    /// As the file says; many do not.
    pub dpi: Option<f64>,
}

#[derive(Default)]
struct Walk {
    size: Option<(usize, usize)>,
    dpi: Option<f64>,
    /// The parts of the picture, one for each colour, and those whose data began.
    parts: Vec<u8>,
    begun: Vec<u8>,
    ended: bool,
}

fn pair(b: &[u8], at: usize) -> Option<usize> {
    Some((*b.get(at)? as usize) << 8 | *b.get(at + 1)? as usize)
}

impl Walk {
    fn segment(&mut self, marker: u8, b: &[u8]) -> Option<()> {
        match marker {
            0xe0 if b.starts_with(b"JFIF\0") => {
                let (unit, x) = (*b.get(7)?, pair(b, 8)? as f64);
                let per_inch = match unit {
                    1 => x,
                    2 => x * 2.54,
                    _ => 0.0,
                };
                self.dpi = (per_inch > 0.0).then_some(per_inch);
            }
            0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => {
                self.size = Some((pair(b, 3)?, pair(b, 1)?));
                self.parts = b.get(6..6 + *b.get(5)? as usize * 3)?.chunks_exact(3).map(|p| p[0]).collect();
            }
            0xda => self.begun.extend(b.get(1..1 + *b.first()? as usize * 2)?.chunks_exact(2).map(|p| p[0])),
            _ => {}
        }
        Some(())
    }

    /// Goes from marker to marker, up to the end one.
    fn follow(&mut self, data: &[u8], mut at: usize) -> Option<()> {
        loop {
            // Between two segments lies the picture itself, where a 0xff is followed by 0 or a restart mark.
            at += data.get(at..)?.iter().position(|b| *b == 0xff)?;
            while *data.get(at)? == 0xff {
                at += 1;
            }
            let marker = data[at];
            at += 1;
            match marker {
                0xd9 => {
                    self.ended = true;
                    return Some(());
                }
                0x00 | 0x01 | 0xd0..=0xd8 => {}
                _ => {
                    let size = pair(data, at).filter(|n| *n >= 2)?;
                    self.segment(marker, data.get(at + 2..at + size)?)?;
                    at += size;
                }
            }
        }
    }
}

fn walk(data: &[u8]) -> Option<Walk> {
    let start = data.windows(2).position(|w| w == [0xff, 0xd8])? + 2;
    let mut w = Walk::default();
    // It stops where the file does.
    let _ = w.follow(data, start);
    Some(w)
}

/// True when the data runs out before the end marker. Even with that alone missing, Poppler loses the last rows.
pub fn cut(data: &[u8]) -> bool {
    walk(data).is_some_and(|w| !w.ended || w.parts.is_empty() || w.parts.iter().any(|p| !w.begun.contains(p)))
}

pub fn info(data: &[u8]) -> Option<Info> {
    let w = walk(data)?;
    let (width, height) = w.size.filter(|s| s.0 > 0 && s.1 > 0)?;
    Some(Info { width, height, channels: w.parts.len(), dpi: w.dpi })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// The JPEGs of a PDF of the collection, as they lie in it.
    pub fn photos(name: &str) -> Vec<Vec<u8>> {
        let path = format!("{}/tests/corpus/pdf/{name}.pdf", env!("CARGO_MANIFEST_DIR"));
        let data = std::fs::read(path).unwrap();
        let find = |from: usize, what: &[u8]| data[from..].windows(what.len()).position(|w| w == what).map(|i| i + from);
        let (mut out, mut at) = (Vec::new(), 0);
        while let Some(start) = find(at, b"stream\n\xff\xd8") {
            at = find(start, b"\nendstream").unwrap();
            out.push(data[start + 7..at].to_vec());
        }
        out
    }

    #[test]
    fn a_whole_photo_is_not_called_cut() {
        let all: Vec<_> = ["image-codecs", "image-scan-rotated", "image-photos"].iter().flat_map(|n| photos(n)).collect();
        assert!(all.len() >= 8, "{}", all.len());
        for (i, photo) in all.iter().enumerate() {
            assert!(!cut(photo), "photo {i}");
            assert!(!cut(&[photo, &b"\r\n\0\0"[..]].concat()), "photo {i} with something after it");
        }
    }

    #[test]
    fn a_cut_anywhere_is_found() {
        for name in ["image-codecs", "image-scan-rotated", "image-photos"] {
            for (i, photo) in photos(name).iter().enumerate() {
                let whole = photo.len();
                for at in (1..40).map(|part| whole * part / 40).chain([whole - 9, whole - 2, whole - 1]) {
                    assert!(cut(&photo[..at.max(3)]), "{name} {i} cut at {at} of {whole}");
                }
            }
        }
    }

    #[test]
    fn reads_size_and_resolution() {
        let i = info(&photos("image-scan-rotated")[0]).unwrap();
        assert_eq!((i.width, i.height, i.channels, i.dpi), (877, 620, 1, Some(75.0)));
        assert!(info(b"hello").is_none() && info(b"\xff\xd8").is_none() && !cut(b"hello"));
    }
}
