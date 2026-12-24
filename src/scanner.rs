//! Scans through the launcher, which runs SANE's `scanimage` outside the sandbox and hands back the image.
use crate::guard;
use crate::measure::{MAX_BYTES, Scan};
use serde_json::Value;
use std::fs::File;
use std::io::Read;

/// The scanners found now, as the launcher tells them: `name` and `label`.
pub fn devices(stopped: &dyn Fn() -> bool) -> Result<Value, String> {
    Ok(guard::scanners(stopped)?["scanners"].clone())
}

/// Grey, about 300 dpi, the whole A4 glass. The launcher asks the user first. None: the answer was no.
pub fn scan(name: &str, stopped: &dyn Fn() -> bool) -> Result<Option<Scan>, String> {
    guard::scan(name, stopped)?.map(|(image, dpi)| read(image, dpi)).transpose()
}

fn read(image: File, dpi: f64) -> Result<Scan, String> {
    let mut bytes = Vec::new();
    image.take(MAX_BYTES + 1).read_to_end(&mut bytes).map_err(|e| format!("Não consegui ler a imagem do scanner: {e}"))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("O scanner mandou uma imagem grande demais.".into());
    }
    Scan::from_pnm(&bytes, dpi)
}

/// Any image the user picks in the dialog of the launcher. None: nothing was picked.
pub fn pick(stopped: &dyn Fn() -> bool) -> Result<Option<Scan>, String> {
    guard::image(stopped)?.map(Scan::from_file).transpose()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_endless_image_is_refused() {
        let file = |size: u64| {
            let path = crate::sheet::tests::dir("scanner").join(size.to_string());
            std::fs::write(&path, b"P5 2 2 255\nabcd").unwrap();
            std::fs::OpenOptions::new().write(true).open(&path).unwrap().set_len(size).unwrap();
            File::open(path).unwrap()
        };
        assert_eq!(read(file(15), 300.0).unwrap().grey, b"abcd");
        assert!(read(file(MAX_BYTES + 1), 300.0).is_err_and(|e| e.contains("grande demais")));
        assert!(Scan::from_file(file(MAX_BYTES + 1)).is_err_and(|e| e.contains("grande demais")));
    }
}
