//! The printer test: a page of marks goes out as any job does, and a scan of it says what the printer did.
use crate::cups::{self, Queue};
use crate::measure::{Expected, LOSS_LIMIT, Loss, Measurement, POSITION_LIMIT, Problem, SCALE_LIMIT, SCANNER_ERROR, Scan, Unmeasured, Verdict, measure, moved_text, number};
use crate::pixels;
use crate::sheet::{MM, Paper};
use crate::testpage::{self, Layout};
use crate::verified::{Combination, Outcome, Route, Status, Verified, new_id};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::{Mutex, PoisonError};

/// Millimetres, when the paper shows on both sides.
const POSITION_ERROR: f64 = 0.5;

/// What the print screen has chosen.
#[derive(Clone, Deserialize)]
pub struct Setup {
    queue: String,
    #[serde(default)]
    model: String,
    #[serde(default)]
    device: String,
    ppd: String,
    pub paper: Paper,
    options: Vec<(String, String)>,
    /// The same in words, for the page and the result.
    #[serde(default)]
    about: String,
}

/// The last measurement of a test page that did not show all of it, for the next scan to complete.
static PART: Mutex<Option<(u32, Measurement)>> = Mutex::new(None);

impl Setup {
    pub fn combination(&self) -> Combination {
        let ppd = std::fs::read(&self.ppd).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        let options = cups::job_options(&self.paper.key, 1, &self.options);
        let route = if pixels::plan(&ppd, (self.paper.width, self.paper.height), &options).is_ok() { Route::Pixels } else { Route::Pdf };
        let queue = Queue { name: self.queue.clone(), info: String::new(), model: self.model.clone(), device: self.device.clone(), default: false };
        Combination::new(&queue, &ppd, &self.paper, &options, route)
    }

    fn layout(&self) -> Result<Layout, String> {
        Layout::new(self.paper.width / MM, self.paper.height / MM)
    }

    fn expected(&self, id: u32) -> Result<Expected, String> {
        let p = &self.paper;
        Ok(Expected { id, layout: self.layout()?, margins: [p.left, p.right, p.top, p.bottom].map(|m| m / MM) })
    }

    pub fn write(&self, out: &Path) -> Result<u32, String> {
        let id = new_id();
        testpage::write(out, &self.layout()?, id, &self.about).map(|()| id)
    }

    pub fn status(&self) -> Result<Value, String> {
        let (state, sent) = match Verified::open()?.status(&self.combination()) {
            Status::Never => ("never", None),
            Status::Changed => ("changed", None),
            Status::Tested(Outcome::Verified, r) => ("verified", Some(r)),
            Status::Tested(Outcome::VerifiedExceptPosition, r) => ("position", Some(r)),
            Status::Tested(Outcome::Wrong, r) => ("wrong", Some(r)),
        };
        Ok(json!({"state": state, "pdf": sent.map(|r| r == Route::Pdf)}))
    }

    /// A page printed with these settings before, if any.
    pub fn waiting(&self) -> Option<u32> {
        Verified::open().ok()?.waiting(&self.combination())
    }

    pub fn printed(&self, id: u32, sent: Route) -> Result<(), String> {
        Verified::open()?.printed(id, &self.combination(), sent)
    }

    pub fn not_printed(&self, id: u32) {
        if let Err(e) = Verified::open().and_then(|v| v.not_printed(id)) {
            eprintln!("piduf: {e}");
        }
    }

    /// The person says that the sheet stood upright, though the drawing lay across the glass.
    pub fn sideways(&self, id: u32) -> Result<Value, String> {
        Verified::open()?.finish(id, &self.combination(), &Verdict::Wrong(vec![Problem::Sideways]))?;
        Ok(json!({
            "state": "wrong", "title": "Parece que saiu deitada", "rows": [],
            "text": "Se a folha estava em pé no vidro, a impressora girou a página. A imagem sozinha não prova isso: se a folha estava deitada, escaneie de novo com ela em pé.",
        }))
    }

    /// Measures one scan, joins it with what an earlier one already showed, and keeps the result.
    pub fn judge(&self, id: u32, scan: &Scan, from_file: bool) -> Result<Value, String> {
        let expected = self.expected(id)?;
        let lost = |e: Unmeasured| json!({"state": "unmeasured", "text": e.text()});
        let one = match measure(scan, &expected) {
            Ok(m) => m,
            Err(Unmeasured::Across) => return Ok(json!({"state": "across"})),
            Err(e) => return Ok(lost(e)),
        };
        let before = PART.lock().unwrap_or_else(PoisonError::into_inner).take().filter(|p| p.0 == id);
        let all = match before.map_or(Ok(one.clone()), |(_, b)| b.join(&one)) {
            Ok(m) => m,
            Err(e) => return Ok(lost(e)),
        };
        let verdict = all.judge(&expected);
        Verified::open()?.finish(id, &self.combination(), &verdict)?;
        let mut news = report(&all, &verdict, &expected);
        if from_file && matches!(verdict, Verdict::Wrong(_)) {
            news["text"] = json!(format!("{}\nA conta usa a resolução escrita na imagem, {:.0} dpi. Se ela foi mudada depois de escanear, o resultado não vale.", news["text"].as_str().unwrap_or_default(), scan.dpi));
        }
        if matches!(verdict, Verdict::Incomplete(_) | Verdict::VerifiedExceptPosition) {
            *PART.lock().unwrap_or_else(PoisonError::into_inner) = Some((id, all));
        }
        Ok(news)
    }
}

/// Says what was measured, and no more than that.
fn report(m: &Measurement, verdict: &Verdict, expected: &Expected) -> Value {
    let row = |label: &str, value: String, good: Option<bool>| json!({"label": label, "value": value, "good": good});
    let [x, y] = m.scale.map(|s| format!("{}%", number(s)));
    let resized = m.scale.iter().any(|s| (s - 100.0).abs() > SCALE_LIMIT) || (m.scale[0] - m.scale[1]).abs() > SCALE_LIMIT;
    let size = row("Tamanho", if x == y { x } else { format!("{x} na largura, {y} na altura") }, Some(!resized));

    let shifts = [m.moved(true), m.moved(false)].map(|s| s.filter(|s| s.both));
    let moved = verdict_has(verdict, |p| matches!(p, Problem::Moved(..)));
    let place = match (moved, shifts) {
        (Some(Problem::Moved(x, y)), _) => row("Posição", format!("Cerca de {}", moved_text(*x, *y)), Some(false)),
        (_, [Some(x), Some(y)]) if !m.sideways => {
            let text = moved_text(x.mm, y.mm);
            row("Posição", if text.is_empty() { "Certa".into() } else { text }, Some(x.mm.abs().max(y.mm.abs()) <= POSITION_LIMIT))
        }
        _ => row("Posição", "Não deu para medir".into(), None),
    };

    let missing: Vec<f64> = m.lost.iter().map(|l| match l { Loss::Seen(mm) | Loss::AtMost(mm) => *mm }).collect();
    let within = |i: usize| missing[i] <= expected.margins[i] + LOSS_LIMIT;
    let margin = expected.margins.iter().copied().fold(0.0, f64::max);
    let cut = verdict_has(verdict, |p| matches!(p, Problem::Lost(..))).is_some();
    let edges = if cut {
        row("Beiradas", "Cortadas".into(), Some(false))
    } else if !(0..4).all(within) {
        row("Beiradas", "Falta ver".into(), None)
    } else if margin >= 0.25 {
        row("Beiradas", format!("Só falta a margem da impressora, {} mm", number(margin)), Some(true))
    } else {
        let most = missing.iter().copied().fold(0.0, f64::max);
        row("Beiradas", if most < 0.25 { "Nada cortado".into() } else { format!("Até {} mm cortados", number(most)) }, Some(true))
    };

    let precise = format!("A medida pode errar {}% no tamanho e {} mm na posição.", number(SCANNER_ERROR), number(POSITION_ERROR));
    let (state, title, text) = match verdict {
        Verdict::Verified => ("verified", "Conferida", format!("O papel saiu como na prévia. Aceito até {}% de diferença no tamanho e {} mm na posição. {precise}", number(SCALE_LIMIT), number(POSITION_LIMIT))),
        Verdict::VerifiedExceptPosition => (
            "position",
            "Conferida, menos a posição",
            format!("O tamanho e as beiradas estão certos. Para medir a posição, as beiradas do papel precisam aparecer dos quatro lados. Se quiser, escaneie de novo a mesma folha, com a folga do outro lado. A medida pode errar {}% no tamanho.", number(SCANNER_ERROR)),
        ),
        Verdict::Incomplete(sides) => {
            let sides: Vec<_> = sides.iter().map(|s| s.text()).collect();
            ("incomplete", "Falta ver a folha inteira", format!("Até aqui está certo, mas uma parte da folha não apareceu ({}). Afaste a folha da borda do vidro desse lado e escaneie de novo.", sides.join(", ")))
        }
        Verdict::Wrong(problems) => {
            let mut text = problems.iter().map(Problem::text).collect::<Vec<_>>().join("\n");
            if let Some(Problem::Scale(x, y)) = problems.iter().find(|p| matches!(p, Problem::Scale(x, y) if (x - y).abs() <= SCALE_LIMIT)) {
                text += &format!("\n10 cm na tela saem com cerca de {} cm no papel.", format!("{:.1}", (x + y) / 20.0).replace('.', ","));
            }
            ("wrong", "Saiu errada", format!("{text}\nO que você imprimir com estes ajustes pode sair do mesmo jeito. {precise}"))
        }
    };
    let turned = m.sideways || m.mirrored;
    let shown = if let Verdict::Wrong(_) = verdict { (!turned).then(|| json!({"scale": m.scale, "moved": shifts.map(|s| s.map_or(0.0, |s| s.mm))})) } else { None };
    json!({"state": state, "title": title, "text": text, "rows": [size, place, edges], "shown": shown})
}

fn verdict_has(verdict: &Verdict, which: impl Fn(&Problem) -> bool) -> Option<&Problem> {
    let Verdict::Wrong(problems) = verdict else { return None };
    problems.iter().find(|p| which(p))
}
