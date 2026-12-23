//! `piduf --conferir`: tries every queue without printing. Jobs are held, compared and cancelled.
use crate::sheet::{self, MM, Scale};
use crate::{cups, store};
use std::path::Path;

/// Hand written PDF: a mark near the top left corner, a small one at the bottom right.
pub fn make(path: &Path, w: f64, h: f64, bleed: bool) -> std::io::Result<()> {
    let paint = if bleed { format!("0.7 0.8 1 rg 0 0 {w} {h} re f ") } else { String::new() };
    let body = format!("{paint}0 g 40 {} 100 50 re f {} 40 20 20 re f", h - 90.0, w - 60.0);
    let objects = [
        "<</Type/Catalog/Pages 2 0 R>>".to_string(),
        "<</Type/Pages/Kids[3 0 R]/Count 1>>".to_string(),
        format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 {w} {h}]/Contents 4 0 R>>"),
        format!("<</Length {}>>stream\n{body}\nendstream", body.len()),
    ];
    let mut pdf = String::from("%PDF-1.4\n");
    let mut at = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        at.push(pdf.len());
        pdf += &format!("{} 0 obj{o}endobj\n", i + 1);
    }
    let start = pdf.len();
    pdf += "xref\n0 5\n0000000000 65535 f \n";
    for a in at {
        pdf += &format!("{a:010} 00000 n \n");
    }
    pdf += &format!("trailer<</Size 5/Root 1 0 R>>\nstartxref\n{start}\n%%EOF");
    std::fs::write(path, pdf)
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
    for (label, w, h) in [("deitada", 297.0 * MM, 210.0 * MM), ("em pé", 210.0 * MM, 297.0 * MM), ("cartão", 90.0 * MM, 55.0 * MM)] {
        make(&source, w, h, true).map_err(|e| e.to_string())?;
        for scale in [Scale::Actual, Scale::Fit] {
            sheet::build(&sheet::open(&source)?, &out, &[0], paper, scale, 0)?;
            cups::rehearse(&out, &ppd.path, &options, dir).map_err(|e| format!("{label} {scale:?}: {e}"))?;
        }
    }
    println!("   folha igual à tela: certo (deitada, em pé e cartão)");
    println!("   impressora: {}", cups::printer_problem(name)?.unwrap_or_else(|| "sem aviso de erro".into()));
    let job = cups::send_held(&out, "Conferência do Piduf", name, &options)?;
    let state = cups::job(job).map(|a| a.get("job-state").cloned().unwrap_or_default());
    cups::cancel(job)?;
    println!("   ajustes na fila: certo (trabalho {job}, estado {}, cancelado)", state?);
    let printed = cups::job(job)?.get("job-impressions-completed").cloned().unwrap_or_else(|| "0".into());
    println!("   páginas impressas: {printed}");
    Ok(())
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
