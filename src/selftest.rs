//! `piduf --conferir`: tries every queue without printing. Jobs are held, compared and cancelled.
use crate::sheet::{self, Checked, MM, Plan, Scale, Watch};
use crate::{cups, pixels, store};
use std::path::Path;
use std::sync::Arc;

/// Hand written PDF: a mark near the top left corner, a small one at the bottom right.
pub fn make(path: &Path, w: f64, h: f64, bleed: bool) -> std::io::Result<()> {
    let paint = if bleed { format!("0.7 0.8 1 rg 0 0 {w} {h} re f ") } else { String::new() };
    make_with(path, w, h, &format!("{paint}0 g 40 {} 100 50 re f {} 40 20 20 re f", h - 90.0, w - 60.0))
}

/// One page with this content. It may use font F and the transparency states Half and Multiply.
pub fn make_with(path: &Path, w: f64, h: f64, body: &str) -> std::io::Result<()> {
    let resources = "<</Font<</F<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>>>/ExtGState<</Half<</ca 0.5>>/Multiply<</BM/Multiply>>>>>>";
    let objects = [
        "<</Type/Catalog/Pages 2 0 R>>".to_string(),
        "<</Type/Pages/Kids[3 0 R]/Count 1>>".to_string(),
        format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 {w} {h}]/Resources{resources}/Contents 4 0 R>>"),
        format!("<</Length {}>>stream\n{body}\nendstream", body.len()),
    ];
    std::fs::write(path, assemble(&objects.map(String::into_bytes)))
}

/// A PDF of these objects, numbered from 1. The first is the catalog.
pub fn assemble(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for (i, o) in objects.iter().enumerate() {
        table += &format!("{:010} 00000 n \n", pdf.len());
        pdf.extend(format!("{} 0 obj", i + 1).bytes());
        pdf.extend(o);
        pdf.extend(b"\nendobj\n");
    }
    table += &format!("trailer<</Size {}/Root 1 0 R>>\nstartxref\n{}\n%%EOF", objects.len() + 1, pdf.len());
    pdf.extend(table.bytes());
    pdf
}

fn queue(name: &str, dir: &Path) -> Result<(), String> {
    let ppd = cups::load_ppd(name)?;
    let wanted = ppd.default_of("PageSize").unwrap_or_default();
    let paper = ppd.papers.iter().find(|p| p.key == wanted).unwrap_or(&ppd.papers[0]);
    let picks: Vec<(String, String)> = ["MediaType", "ColorModel", "cupsPrintQuality", "Duplex", "InputSlot"]
        .iter()
        .filter_map(|k| ppd.default_of(k).map(|v| (k.to_string(), v.to_string())))
        .collect();
    let options = cups::job_options(&paper.key, 2, &picks);
    let (source, out) = (dir.join("in.pdf"), dir.join("out.pdf"));
    let mut ready = None;
    for (label, w, h) in [("deitada", 297.0 * MM, 210.0 * MM), ("em pé", 210.0 * MM, 297.0 * MM), ("cartão", 90.0 * MM, 55.0 * MM)] {
        make(&source, w, h, true).map_err(|e| e.to_string())?;
        for scale in [Scale::Actual, Scale::Fit] {
            let source = Arc::new(sheet::open(&source)?);
            let places = sheet::build(&source, &out, &[0], paper, scale, 0)?.iter().map(|r| r.place).collect();
            let checked = sheet::check(&Plan { source, paper: (paper.width, paper.height), places }, &out, &Watch::NOBODY).map_err(|e| format!("{label} {scale:?}: {e}"))?;
            cups::rehearse(&checked, &ppd.path, &options, dir, &Watch::NOBODY).map_err(|e| format!("{label} {scale:?}: {e}"))?;
            ready = Some(checked);
        }
    }
    println!("   folha igual à tela: certo (deitada, em pé e cartão)");
    println!("   impressora: {}", cups::printer_problem(name)?.unwrap_or_else(|| "sem aviso de erro".into()));
    let checked = ready.ok_or("nenhuma folha conferida")?;
    let job = cups::send_held(&checked, "Conferência do Piduf", name, &options).map_err(|e| e.text)?;
    let state = cups::job(job).map(|a| a.get("job-state").cloned().unwrap_or_default());
    cups::cancel(job)?;
    println!("   ajustes na fila: certo (trabalho {job}, estado {}, cancelado)", state?);
    let printed = cups::job(job)?.get("job-impressions-completed").cloned().unwrap_or_else(|| "0".into());
    println!("   páginas impressas: {printed}");
    finished(name, &ppd.path, (paper.width, paper.height), &options, &checked, dir)
}

/// The same held test with finished page images, where the queue takes them.
fn finished(name: &str, ppd: &str, paper: (f64, f64), options: &[(String, String)], sheet: &Checked, dir: &Path) -> Result<(), String> {
    let text = String::from_utf8_lossy(&std::fs::read(ppd).map_err(|e| e.to_string())?).into_owned();
    let spec = match pixels::plan(&text, paper, options) {
        Ok(s) => s,
        Err(e) => {
            println!("   páginas prontas: não, vai em PDF ({e})");
            return Ok(());
        }
    };
    println!("   páginas prontas: {}, {}x{} pontos, {}x{} dpi", spec.format.mime(), spec.width, spec.height, spec.dpi.0, spec.dpi.1);
    let options = pixels::job_options(options);
    let ready = pixels::write(sheet, spec, 2, &dir.join("out.pages"), &Watch::NOBODY, &Watch::NOBODY).map_err(|e| e.to_string())?;
    ready.rehearse(Path::new(ppd), &options, &Watch::NOBODY).map_err(|e| e.to_string())?;
    let job = cups::send_held(&ready, "Conferência do Piduf", name, &options).map_err(|e| e.text)?;
    let wrong = cups::job(job).map(|a| ready.wrong_in_queue(&a));
    cups::cancel(job)?;
    match wrong? {
        Some(w) => Err(w),
        None => {
            println!("   páginas prontas na fila: certo (trabalho {job}, cancelado)");
            Ok(())
        }
    }
}

pub fn run() -> i32 {
    let queues = match cups::queues() {
        Ok(q) => q,
        Err(e) => {
            println!("Não consegui falar com o CUPS: {e}");
            return 1;
        }
    };
    if queues.is_empty() {
        println!("Nenhuma impressora instalada.");
    }
    let Ok(dir) = store::folder().map(|d| d.join(format!("conferir-{}", std::process::id()))) else { return 1 };
    let _ = std::fs::create_dir_all(&dir);
    let mut bad = 0;
    for q in queues {
        println!("{}", q.info);
        if let Err(e) = queue(&q.name, &dir) {
            println!("   ERRO: {e}");
            bad = 1;
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    bad
}
