//! "Make editable with AI": the question editor asks the teacher's own AI to redraw a cropped
//! figure with a generator from the Figures catalog. It runs in the background and is never trusted
//! blindly: a warning first, the result beside the original, and the teacher decides.
//!
//! - **Catalog only**, in code: a run is a fit only when the import's own checks accept it, and a
//!   freeform `geometry-diagram` is accepted only for a figure the source reading shows to be
//!   geometry ([`is_geometry`]). Anything else is "no fit": the crop stays, and the teacher can ask
//!   for the figure to be added ("Request this figure", kept in `figure_requests.json`).
//! - **Routes**: the teacher's own key ([`Route::OwnKey`]) or the verSHion account server
//!   ([`Route::Account`]), which prices the redraw (2 credits, or a monthly free redraw), picks the
//!   model, and offers "Try a stronger model" (5 credits) after a no fit or a discard. On the account
//!   route the app reports each outcome, and nothing is charged when nothing fits.
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use egui::{Align, CornerRadius, Frame, Id as UiId, Layout, Margin, Modal, RichText, Stroke, Ui, Vec2};
use serde_json::Value;

use crate::model::{FigureSpec, Id, ImageRef};
use crate::theme;

/// egui memory key the editor's image row sets to open the modal.
pub const REQ_KEY: &str = "vershion_ai_redraw_request";
/// Id of the modal's area.
pub const MODAL_ID: &str = "vershion_ai_redraw";
/// The warning the teacher sees before a run and again beside its result.
pub const WARNING: &str = "AI redraws are not perfect and can make mistakes. Check every label, value and scale against the original before you use it.";
/// What the account server charges for a redraw and for "Try a stronger model", when its price list
/// has not been read (the server alone decides; the app shows its price list's, see [`prices`]).
pub const FIGURE_CREDITS: i64 = 2;
pub const STRONG_CREDITS: i64 = 5;
/// egui memory key of the prices from the server's price list (see [`publish_prices`]).
const PRICES_KEY: &str = "vershion_ai_redraw_prices";

/// Puts the server's redraw prices (from the account balance's price list) where the image row and
/// the dialog read them; the fallbacks stand in until the list is read.
pub fn publish_prices(ctx: &egui::Context, credits: Option<&crate::share::api::Credits>) {
    let (f, s) = match credits {
        Some(crate::share::api::Credits::Counted { figure_credits, strong_credits, .. }) => (figure_credits.unwrap_or(FIGURE_CREDITS), strong_credits.unwrap_or(STRONG_CREDITS)),
        _ => (FIGURE_CREDITS, STRONG_CREDITS),
    };
    ctx.data_mut(|d| d.insert_temp(UiId::new(PRICES_KEY), (f, s)));
}

/// (redraw, stronger model) credits, as last published.
pub fn prices(ctx: &egui::Context) -> (i64, i64) {
    ctx.data(|d| d.get_temp::<(i64, i64)>(UiId::new(PRICES_KEY))).unwrap_or((FIGURE_CREDITS, STRONG_CREDITS))
}

/// The out-of-credits view's words (owner, 2026-12-06).
pub const BUY_OR_BY_HAND: &str = "Buy credits, or make it editable by hand.";
/// Said on the account route, where a no fit is given back.
pub const NO_CHARGE: &str = "No credits are used when nothing fits.";
/// egui memory key of the cached "AI is set up" answer (see [`publish_ready`]).
const READY_KEY: &str = "vershion_ai_redraw_ready";

/// Asks for the modal; it opens over the editor on the next draw (see `App::draw_ai_redraw`).
pub fn request(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(UiId::new(REQ_KEY), true));
}

fn take_request(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| d.remove_temp::<bool>(UiId::new(REQ_KEY))).unwrap_or(false)
}

// ---------- where a redraw runs ----------

/// Which AI a redraw uses.
#[derive(Clone, Debug)]
pub enum Route {
    /// The provider and model in Settings → AI, billed to the teacher's own key.
    OwnKey(crate::ai::AiCfg),
    /// The verSHion account server: priced in credits, models chosen by the server.
    Account(crate::ai::AiCfg),
}

/// Which route, without its settings (what the editor's image row and the dialog show).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteKind {
    OwnKey,
    Account,
}

impl Route {
    pub fn kind(&self) -> RouteKind {
        match self {
            Route::OwnKey(_) => RouteKind::OwnKey,
            Route::Account(_) => RouteKind::Account,
        }
    }
}

/// The image row's button: with its price on the account route.
pub fn button_label(kind: RouteKind, credits: i64) -> String {
    match kind {
        RouteKind::OwnKey => "Make editable with AI".into(),
        RouteKind::Account => format!("Make editable with AI · {credits} credits"),
    }
}

/// "Try a stronger model": only on the account route.
pub fn strong_label(credits: i64) -> String {
    format!("Try a stronger model · {credits} credits")
}

/// Whether "Make editable with AI" can run on these settings: Ok(route), or Err(the hint shown
/// instead of the button).
pub fn route_for(settings: &crate::app::Settings) -> Result<Route, &'static str> {
    if cfg!(target_arch = "wasm32") {
        return Err("Make editable with AI runs in the desktop app.");
    }
    let cfg = crate::ai::AiCfg::from(settings);
    if cfg.provider == "account" {
        if !crate::ai::account_ai_ready() {
            return Err("To make figures editable with AI, sign in on the Account screen.");
        }
        return Ok(Route::Account(cfg));
    }
    if !cfg.has_key_or_needs_none() {
        return Err("To make figures editable with AI, add your AI key in Settings → AI.");
    }
    Ok(Route::OwnKey(cfg))
}

/// Puts whether AI is set up where the editor's image row can read it ([`ready`]). Checking reads
/// the key store, so the answer is kept for a few seconds, and redone when the settings change.
/// `forced` (tests, `VERSHION_AI_REDRAW_ROUTE`) stands in for the settings' route.
pub fn publish_ready(ctx: &egui::Context, settings: &crate::app::Settings, forced: Option<RouteKind>) {
    let id = UiId::new(READY_KEY);
    let now = ctx.input(|i| i.time);
    if let Some(kind) = forced {
        ctx.data_mut(|d| d.insert_temp(id, (String::from("forced"), now, Ok::<RouteKind, String>(kind))));
        return;
    }
    let sig = format!("{}|{}|{}|{}|{}", settings.ai_provider, settings.ai_model, settings.ai_base, settings.ollama_base, crate::ai::account_ai_ready());
    let fresh = ctx.data(|d| d.get_temp::<(String, f64, Result<RouteKind, String>)>(id)).is_some_and(|(s, at, _)| s == sig && now - at < 5.0);
    if !fresh {
        let ready = route_for(settings).map(|r| r.kind()).map_err(str::to_string);
        ctx.data_mut(|d| d.insert_temp(id, (sig, now, ready)));
    }
}

/// The route when AI is set up (as last published), else the hint to show.
pub fn ready(ctx: &egui::Context) -> Result<RouteKind, String> {
    ctx.data(|d| d.get_temp::<(String, f64, Result<RouteKind, String>)>(UiId::new(READY_KEY)))
        .map(|(_, _, r)| r)
        .unwrap_or_else(|| Err("To make figures editable with AI, set up AI in Settings → AI.".into()))
}

// ---------- the catalog-only decision ----------

/// What a redraw came to.
#[derive(Clone, Debug)]
pub enum Outcome {
    /// A catalog figure the checks accept.
    Fit { spec: FigureSpec, png: Vec<u8>, note: String },
    /// Nothing in the catalog fits: the crop stays. `reason` is for the teacher.
    NoFit { reason: String },
    /// The account server refused for lack of credits (nothing ran, nothing was charged).
    OutOfCredits { reason: String },
    /// The AI could not finish (a connection or provider error, the time limit, a crash): the crop
    /// stays, and trying again may work.
    Failed { reason: String },
}

/// Words that mark a source as something other than geometry, in its reading's text: a figure that
/// draws one of these with straight strokes (a circuit, a force diagram, a ramp) is not geometry.
const NOT_GEOMETRY: &[&str] = &[
    "circuit", "resistor", "battery", "bulb", "capacitor", "voltmeter", "ammeter", "wire", "current", "voltage", "switch",
    "force", "free-body", "free body", "newton", "tension", "friction", "gravity", "weight", "velocity", "acceleration",
    "lens", "mirror", "ray diagram", "light ray", "incident", "reflected", "refracted", "focal",
    "pulley", "spring", "ramp", "incline", "inclined plane", "block", "cart", "mass", "pendulum", "lever",
    "beaker", "flask", "test tube", "graduated", "buret", "burette", "pipet", "pipette", "syringe", "thermometer",
    "balance", "caliper", "micrometer", "ruler", "meter", "gauge", "dial", "needle",
    "graph", "chart", "histogram", "scatter", "bar graph", "table", "data", "plot",
    "cell", "dna", "rna", "molecule", "atom", "bond", "organism", "pedigree", "food chain", "food web", "cladogram",
    "map", "building", "person", "animal", "plant", "car",
];

/// Whether the figure's source reading (the observation's facts) shows real geometry: a complete
/// straight-stroke inventory with at least one edge, no plot, and nothing in its text that names
/// another kind of figure. Conservative: no reading, an uncertain one, or a doubt is "no".
pub fn is_geometry(facts: Option<&Value>) -> bool {
    let Some(f) = facts else { return false };
    if f.get("plot").is_some_and(|p| !p.is_null()) {
        return false;
    }
    let t = &f["topology"];
    if t["status"].as_str() != Some("complete") || t["edges"].as_array().is_none_or(Vec::is_empty) {
        return false;
    }
    let mut text = String::new();
    for key in ["structure", "labels", "connections", "marks"] {
        text.push(' ');
        text.push_str(&f.get(key).map(Value::to_string).unwrap_or_default().to_lowercase());
    }
    let words: Vec<&str> = text.split(|c: char| !c.is_alphanumeric() && c != '-').filter(|w| !w.is_empty()).collect();
    !NOT_GEOMETRY.iter().any(|t| if t.contains(' ') { text.contains(t) } else { words.iter().any(|w| w == t || w.strip_suffix('s') == Some(t)) })
}

/// Whether a run's error is a verdict on its figure (the source check, the turn limit) rather than
/// a failure to finish.
pub fn figure_verdict(error: &str) -> bool {
    error.starts_with("Source plot contract conflict") || error.contains("turn limit") || error.contains("used all its turns")
}

/// Turns a redraw run into a fit or no fit (see the module notes).
pub fn decide(run: &crate::figure_agent::AgentRun, leak: Option<&str>, passed: bool) -> Outcome {
    let no = |reason: &str| Outcome::NoFit { reason: reason.to_string() };
    if let Some(e) = &run.error {
        if e.contains("cancelled") {
            return no("Cancelled.");
        }
        if e.starts_with(vershion_ai_core::OUT_OF_CREDITS) {
            return Outcome::OutOfCredits { reason: e.trim().to_string() };
        }
        // the figure's own checks stopping it is a no fit; anything else kept the AI from finishing
        if figure_verdict(e) {
            return no("The AI's figure did not match the original closely enough.");
        }
        return Outcome::Failed { reason: e.trim().to_string() };
    }
    if run.declined.is_some() {
        return no("No figure in the catalog fits this picture.");
    }
    if leak.is_some() {
        return no("The AI's figure copied the question's text instead of the figure.");
    }
    if !passed {
        return no(match &run.review {
            Some(v) if !v.matches => "The AI's figure did not match the original closely enough.",
            _ => "The AI did not produce a figure it could check against the original.",
        });
    }
    let (Some(spec), Some(png)) = (&run.spec, &run.png) else { return no("The AI did not produce a figure.") };
    if spec.id == "geometry-diagram" && !is_geometry(run.observation.as_ref().and_then(|o| o.facts.as_ref())) {
        return no("Only the freeform geometry tool could draw it, and this is not a geometry figure, so no figure in the catalog fits it.");
    }
    Outcome::Fit { spec: spec.clone(), png: png.clone(), note: run.note.clone() }
}

// ---------- the background job ----------

/// One figure to redraw.
#[derive(Clone)]
pub struct Request {
    pub crop: Vec<u8>,
    pub stem: String,
    pub label: Option<String>,
    pub route: Route,
    /// "Try a stronger model" (the account route's `figure_strong` service).
    pub strong: bool,
    /// The question it was asked from, sent with the crop's hash so a shipped figure request redraws free.
    pub question: Option<Id>,
    /// Where the run leaves its outcome report for the editor to settle (None: the run reports by itself, as
    /// the headless `VERSHION_REDRAW_AI` does).
    pub report: Option<ReportSlot>,
}

/// Sends how a redraw ended to the account server (`fit`, `no_fit` or `failed`).
pub type Reporter = Box<dyn FnOnce(&'static str) + Send>;

/// The account server's outcome report for one redraw, waiting until the editor knows whether it kept the
/// result. Exactly one report goes: the editor's (`settle`), or `failed` once the run was cancelled (Cancel,
/// the time limit, the modal closing, the question changing), whichever side comes second sends it.
#[derive(Clone, Default)]
pub struct ReportSlot(Arc<std::sync::Mutex<SlotState>>);

#[derive(Default)]
struct SlotState {
    reporter: Option<Reporter>,
    cancelled: bool,
}

impl ReportSlot {
    fn lock(&self) -> std::sync::MutexGuard<'_, SlotState> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }
    /// The run's side: hands over its reporter, or reports `failed` at once when the run was cancelled.
    pub fn offer(&self, r: Reporter) {
        let mut g = self.lock();
        if g.cancelled {
            drop(g);
            send_report(r, "failed");
        } else {
            g.reporter = Some(r);
        }
    }
    /// The editor's side: reports `said` if a report is waiting (once).
    pub fn settle(&self, said: &'static str) {
        let r = self.lock().reporter.take();
        if let Some(r) = r {
            send_report(r, said);
        }
    }
    /// The run was stopped: whatever comes of it is a failure.
    pub fn cancel(&self) {
        let r = {
            let mut g = self.lock();
            g.cancelled = true;
            g.reporter.take()
        };
        if let Some(r) = r {
            send_report(r, "failed");
        }
    }
}

/// A report is a network call: off the UI thread.
fn send_report(r: Reporter, said: &'static str) {
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::spawn(move || r(said));
    #[cfg(target_arch = "wasm32")]
    r(said);
}

/// What the editor reports for an outcome it is about to show (`kept`: the result is for the question open).
pub fn outcome_report(out: &Outcome, kept: bool) -> &'static str {
    match out {
        Outcome::Fit { .. } if kept => "fit",
        Outcome::NoFit { reason } if kept && reason != "Cancelled." => "no_fit",
        _ => "failed",
    }
}

/// What does the redraw: the model ([`model_runner`]) or, in tests and screenshots, a stand-in. It
/// gets the request and the cancel flag, and blocks until it has an outcome.
pub type Runner = Arc<dyn Fn(Request, Arc<AtomicBool>) -> Outcome + Send + Sync>;

/// The real redraw on the request's route, with the run it came from (the headless
/// `VERSHION_REDRAW_AI` prints both; the editor keeps only the outcome).
#[cfg(not(target_arch = "wasm32"))]
pub fn redraw(req: Request, cancel: Arc<AtomicBool>) -> (Outcome, crate::figure_agent::AgentRun) {
    let (cfg, service) = match &req.route {
        Route::OwnKey(cfg) => (cfg, "figure"),
        Route::Account(cfg) => (cfg, if req.strong { "figure_strong" } else { "figure" }),
    };
    let reporter_of = |handle: crate::ai::OutcomeReport| -> Reporter {
        Box::new(move |said| {
            if let Err(e) = handle.send(said) {
                eprintln!("redraw outcome not reported: {e}");
            }
        })
    };
    // the account server charges only a fit. With the editor, the report goes to its slot the moment the session
    // opens: the editor settles it (a cancel, the time limit, a dropped result or a crash are failures), so even a
    // run that dies on the way still reports. Headless, the run reports when it ends.
    let on_started: Option<Box<dyn FnOnce(crate::ai::OutcomeReport) + Send>> = match (&req.route, &req.report) {
        (Route::Account(_), Some(slot)) => {
            let slot = slot.clone();
            Some(Box::new(move |h| slot.offer(reporter_of(h))))
        }
        _ => None,
    };
    let done = crate::ai::redraw_catalog_only_reported(req.crop.clone(), &req.stem, req.label.as_deref(), cfg, service, req.question.as_deref(), cancel.clone(), on_started);
    let out = decide(&done.run, done.leak.as_deref(), done.passed);
    if matches!(req.route, Route::Account(_)) && req.report.is_none() {
        reporter_of(done.report_handle())(if cancel.load(Ordering::Relaxed) { "failed" } else { outcome_report(&out, true) });
    }
    (out, done.run)
}

/// The real redraw as a [`Runner`].
#[cfg(not(target_arch = "wasm32"))]
pub fn model_runner() -> Runner {
    Arc::new(|req: Request, cancel: Arc<AtomicBool>| redraw(req, cancel).0)
}

/// A redraw under way on its own thread. Dropping it cancels it.
pub struct Job {
    rx: std::sync::mpsc::Receiver<Outcome>,
    cancel: Arc<AtomicBool>,
    pub started: web_time::Instant,
    /// The question and crop it was started for: a result for anything else is dropped.
    pub qid: Option<Id>,
    pub crop_file: String,
    /// Its outcome report, settled by the editor (or `failed` once cancelled).
    pub report: ReportSlot,
}

impl Job {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn start(mut req: Request, runner: Runner, qid: Option<Id>, crop_file: String, ctx: &egui::Context) -> Job {
        let (tx, rx) = std::sync::mpsc::channel();
        let report = req.report.get_or_insert_with(ReportSlot::default).clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| runner(req, flag)))
                .unwrap_or_else(|_| Outcome::Failed { reason: "The AI redraw crashed.".into() });
            let _ = tx.send(out);
            ctx.request_repaint();
        });
        Job { rx, cancel, started: web_time::Instant::now(), qid, crop_file, report }
    }

    /// Stops it: no further model request is made, its result, if one still comes, is dropped, and the
    /// account server hears it failed.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.report.cancel();
    }

    /// The editor's word on the outcome it got (see [`outcome_report`]).
    pub fn settle(&self, said: &'static str) {
        self.report.settle(said);
    }

    /// The outcome once there is one. A job that ended without one, or ran past `limit`, is no fit.
    pub fn poll(&self, limit: std::time::Duration) -> Option<Outcome> {
        match self.rx.try_recv() {
            Ok(o) => Some(o),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Outcome::Failed { reason: "The AI redraw stopped without a result.".into() }),
            Err(std::sync::mpsc::TryRecvError::Empty) if self.started.elapsed() > limit => {
                self.cancel();
                Some(Outcome::Failed { reason: format!("It took longer than {} minutes, so it was stopped.", (limit.as_secs() + 59) / 60) })
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel();
    }
}

// ---------- the modal ----------

/// Where the modal is.
pub enum Flow {
    /// The warning, before anything runs.
    Confirm,
    Running(Job),
    /// A catalog figure, beside the original.
    Fit { spec: FigureSpec, png: Vec<u8>, note: String, tex: Option<egui::TextureHandle> },
    /// Nothing fits (or the teacher discarded the figure): the crop stays.
    NoFit { reason: String, discarded: bool },
    /// The AI could not finish: the crop stays; Try again.
    Failed { reason: String },
    /// Out of credits: buy some, or make it editable by hand.
    OutOfCredits { reason: String },
    /// The request form.
    Request { note: String, error: Option<String> },
    /// The request was kept.
    Requested { local: Id },
}

/// The modal's state, owned by `App`.
#[derive(Default)]
pub struct AiRedrawUi {
    pub flow: Option<Flow>,
    /// Stand-in for the model (tests, `VERSHION_AI_REDRAW_CANNED`); None runs the real redraw.
    pub runner: Option<Runner>,
    /// Stand-in for the settings' route (tests, `VERSHION_AI_REDRAW_ROUTE=account|own`).
    pub route_override: Option<RouteKind>,
    /// The run under way or last run was "Try a stronger model".
    pub strong: bool,
}

/// `VERSHION_AI_REDRAW_ROUTE=account|own` (screenshots).
pub fn route_override_from_env() -> Option<RouteKind> {
    match crate::env_var("VERSHION_AI_REDRAW_ROUTE").ok()?.trim() {
        "account" => Some(RouteKind::Account),
        "own" => Some(RouteKind::OwnKey),
        _ => None,
    }
}

/// A stand-in runner from `VERSHION_AI_REDRAW_CANNED=fit|nofit|fail[:ms]` (screenshots): after
/// `ms` (default 1500) it returns a scatterplot drawn by the catalog, no fit, or a provider error.
pub fn canned_runner_from_env() -> Option<Runner> {
    let v = crate::env_var("VERSHION_AI_REDRAW_CANNED").ok()?;
    let (kind, ms) = v.split_once(':').map(|(k, m)| (k.to_string(), m.parse().unwrap_or(1500))).unwrap_or((v.clone(), 1500));
    Some(Arc::new(move |_req: Request, cancel: Arc<AtomicBool>| {
        let until = web_time::Instant::now() + std::time::Duration::from_millis(ms);
        while web_time::Instant::now() < until {
            if cancel.load(Ordering::Relaxed) {
                return Outcome::NoFit { reason: "Cancelled.".into() };
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        match kind.as_str() {
            "fit" => match crate::figure_agent::render_png("scatterplot", &serde_json::json!({})) {
                Ok((spec, png)) => Outcome::Fit { spec, png, note: "A scatter plot of distance against time.".into() },
                Err(e) => Outcome::NoFit { reason: e },
            },
            "fail" => Outcome::Failed { reason: "The AI provider did not answer (connection refused).".into() },
            "credits" => Outcome::OutOfCredits { reason: format!("{} This needs 2 credits; you have 0 first-month, 0 plan and 0 pack credits left.", vershion_ai_core::OUT_OF_CREDITS) },
            _ => Outcome::NoFit { reason: "No figure in the catalog fits this picture.".into() },
        }
    }))
}

/// What the footer asked for this frame.
enum Step {
    None,
    Continue,
    /// "Try again" after a failure: the same model as the run that failed.
    Retry,
    Stronger,
    Cancel,
    Use,
    Discard,
    ToRequest,
    SaveRequest,
    Close,
    BuyCredits,
    ByHand,
}

fn warning_box(ui: &mut Ui, text: &str, big: bool) {
    let col = crate::kit::warn_col();
    Frame::new()
        .fill(col.gamma_multiply(0.10))
        .stroke(Stroke::new(1.0, col.gamma_multiply(0.6)))
        .corner_radius(CornerRadius::same(crate::kit::R_FIELD))
        .inner_margin(Margin::symmetric(12, if big { 10 } else { 6 }))
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.label(RichText::new(egui_phosphor::regular::WARNING).font(theme::icon_font(if big { 20.0 } else { 14.0 })).color(col));
                let t = RichText::new(text).color(col).size(if big { 14.5 } else { 11.5 });
                ui.add(egui::Label::new(if big { t.family(theme::bold_family()) } else { t }).wrap());
            });
        });
}

/// A picture in a field-coloured frame, scaled to fit `max`, with a small caption above.
fn picture(ui: &mut Ui, caption: &str, tex: &egui::TextureHandle, max: Vec2) {
    ui.vertical(|ui| {
        ui.label(theme::muted(caption).size(11.0));
        ui.add_space(2.0);
        Frame::new()
            .fill(theme::field())
            .corner_radius(CornerRadius::same(crate::kit::R_FIELD))
            .inner_margin(Margin::same(6))
            .show(ui, |ui| {
                ui.add(egui::Image::new(tex).max_size(max).maintain_aspect_ratio(true));
            });
    });
}

fn png_texture(ctx: &egui::Context, png: &[u8]) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(png).ok()?.to_rgba8();
    Some(ctx.load_texture(
        "ai_redraw_result",
        egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], &img),
        egui::TextureOptions::LINEAR,
    ))
}

fn right_buttons(ui: &mut Ui, f: impl FnOnce(&mut Ui)) {
    ui.with_layout(Layout::right_to_left(Align::Center), f);
}

impl crate::App {
    /// The "Make editable with AI" modal of the question editor. Call after the editor (and its
    /// other modals) so it stacks on top; consumes the request the image row sets.
    pub fn draw_ai_redraw(&mut self, ctx: &egui::Context) {
        if self.qedit.is_none() {
            // closing the editor ends the redraw (dropping the job cancels it)
            self.ai_redraw.flow = None;
            take_request(ctx);
            return;
        }
        if take_request(ctx) && self.qedit.as_ref().is_some_and(|d| d.can_make_editable()) {
            self.ai_redraw.flow = Some(Flow::Confirm);
        }
        let Some(mut flow) = self.ai_redraw.flow.take() else { return };

        // the question changed under a running redraw (another question, a new picture): stop it now, so
        // nothing it makes is charged
        if let Flow::Running(job) = &flow
            && !self.qedit.as_ref().is_some_and(|d| d.qid == job.qid && d.figure.is_none() && d.image.as_ref().is_some_and(|i| i.file == job.crop_file))
        {
            job.cancel();
        }
        // a finished run becomes its result (for the question and crop it was started for only)
        if let Flow::Running(job) = &flow
            && let Some(out) = job.poll(Self::ai_redraw_limit())
        {
            // a redraw on the account route moved the balance: read it again
            if ready(ctx) == Ok(RouteKind::Account) {
                self.account.model.refresh_credits();
            }
            let same = self.qedit.as_ref().is_some_and(|d| d.qid == job.qid && d.figure.is_none() && d.image.as_ref().is_some_and(|i| i.file == job.crop_file));
            // the account server hears the outcome as shown: a result dropped for another question is a failure
            job.settle(outcome_report(&out, same));
            flow = match (same, out) {
                (false, _) => {
                    self.toast("The question changed while the AI worked; its figure was dropped.");
                    return;
                }
                (true, Outcome::Fit { spec, png, note }) => Flow::Fit { spec, png, note, tex: None },
                (true, Outcome::NoFit { reason }) => Flow::NoFit { reason, discarded: false },
                (true, Outcome::Failed { reason }) => Flow::Failed { reason },
                (true, Outcome::OutOfCredits { reason }) => Flow::OutOfCredits { reason },
            };
        }
        if let Flow::Fit { png, tex, .. } = &mut flow
            && tex.is_none()
        {
            *tex = png_texture(ctx, png);
        }
        let account = ready(ctx) == Ok(RouteKind::Account);
        let (fig_price, strong_price) = prices(ctx);
        let strong = self.ai_redraw.strong;
        let original = self.qedit.as_ref().and_then(|d| d.image.clone());
        let orig_tex = original.as_ref().and_then(|i| crate::qedit::media_texture(&mut self.textures, ctx, &i.file));
        let screen = theme::area_or(ctx.viewport_rect());
        let w = (screen.width() - 80.0).clamp(300.0, 820.0);
        let m = Modal::new(UiId::new(MODAL_ID)).show(ctx, |ui| {
            ui.set_width(w);
            ui.label(theme::serif_strong("Make editable with AI").size(21.0));
            ui.add_space(8.0);
            let mut step = Step::None;
            match &mut flow {
                Flow::Confirm => {
                    warning_box(ui, WARNING, true);
                    ui.add_space(8.0);
                    let how = if account {
                        format!("The verSHion server will try to redraw this picture with a figure from the Figures catalog. If none fits, the picture stays as it is. It costs {fig_price} credits (or one of your free redraws this month) and may take a minute or two. {NO_CHARGE}")
                    } else {
                        "Your AI will try to redraw this picture with a figure from the Figures catalog. If none fits, the picture stays as it is. It uses your AI settings and may take a minute or two.".to_string()
                    };
                    ui.add(egui::Label::new(theme::muted(how).size(12.0)).wrap());
                    ui.add_space(10.0);
                    ui.horizontal(|ui| right_buttons(ui, |ui| {
                        let go = if account { format!("Continue · {fig_price} credits") } else { "Continue".to_string() };
                        if crate::kit::primary_button(ui, &go).clicked() { step = Step::Continue; }
                        if crate::kit::ghost_button(ui, "Cancel").clicked() { step = Step::Cancel; }
                    }));
                }
                Flow::Running(job) => {
                    ui.horizontal_top(|ui| {
                        if let Some(t) = &orig_tex { picture(ui, "Original", t, Vec2::new(220.0, 180.0)); }
                        ui.add_space(12.0);
                        ui.vertical(|ui| {
                            ui.add_space(24.0);
                            ui.horizontal(|ui| {
                                ui.add(egui::Spinner::new().size(18.0));
                                let what = if strong { "Drawing with the stronger model…" } else { "Drawing the figure…" };
                                ui.label(theme::strong(format!("{what} {} s", job.started.elapsed().as_secs())).size(14.0));
                            });
                            ui.add_space(4.0);
                            ui.add(egui::Label::new(theme::muted("Your AI is looking for a catalog figure that matches. Cancelling keeps the picture.").size(12.0)).wrap());
                        });
                    });
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
                    ui.add_space(10.0);
                    ui.horizontal(|ui| right_buttons(ui, |ui| {
                        if crate::kit::ghost_button(ui, "Cancel").clicked() { step = Step::Cancel; }
                    }));
                }
                Flow::Fit { spec, note, tex, .. } => {
                    let wide = w >= 560.0;
                    let side = if wide { (w - 40.0) / 2.0 } else { w - 20.0 };
                    let max = Vec2::new(side.min(360.0), (screen.height() - 360.0).clamp(120.0, 320.0) / if wide { 1.0 } else { 2.0 });
                    let both = |ui: &mut Ui| {
                        if let Some(t) = &orig_tex { picture(ui, "Original", t, max); }
                        if let Some(t) = tex.as_ref() { picture(ui, &format!("AI figure: {}", spec.id), t, max); }
                    };
                    if wide { ui.horizontal_top(both); } else { ui.vertical(both); }
                    if !note.trim().is_empty() {
                        ui.add_space(4.0);
                        ui.add(egui::Label::new(theme::muted(note.trim()).size(11.5)).wrap());
                    }
                    ui.add_space(6.0);
                    warning_box(ui, WARNING, false);
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(theme::muted("After using it, Edit figure opens it in the Figures workspace to fix details; Back to original restores the picture.").size(11.0)).wrap());
                    ui.add_space(10.0);
                    ui.horizontal(|ui| right_buttons(ui, |ui| {
                        if crate::kit::primary_button(ui, "Use this figure").clicked() { step = Step::Use; }
                        if crate::kit::ghost_button(ui, "Discard").clicked() { step = Step::Discard; }
                    }));
                }
                Flow::NoFit { reason, discarded } => {
                    ui.horizontal_top(|ui| {
                        if let Some(t) = &orig_tex { picture(ui, "Original (kept)", t, Vec2::new(220.0, 180.0)); }
                        ui.add_space(12.0);
                        ui.vertical(|ui| {
                            ui.add_space(20.0);
                            let head = if *discarded { "The original picture was kept." } else { "No figure in the catalog fits." };
                            ui.label(theme::strong(head).size(15.0));
                            ui.add_space(4.0);
                            // (the reason, unless it only says what the heading says)
                            if !*discarded && !reason.starts_with("No figure in the catalog fits") {
                                ui.add(egui::Label::new(theme::muted(reason.as_str()).size(12.0)).wrap());
                            }
                            ui.add_space(4.0);
                            let more = if account && !strong {
                                format!("A stronger model may manage it: {strong_price} credits, and nothing if it finds no fit either. You can also ask for this figure to be added to the catalog, and Make editable still lets you build one by hand.")
                            } else {
                                "You can ask for this figure to be added to the catalog. Make editable still lets you build one by hand.".to_string()
                            };
                            if account && !*discarded && !strong {
                                ui.add(egui::Label::new(theme::muted(NO_CHARGE).size(12.0)).wrap());
                            }
                            ui.add(egui::Label::new(theme::muted(more).size(12.0)).wrap());
                        });
                    });
                    ui.add_space(10.0);
                    ui.horizontal(|ui| right_buttons(ui, |ui| {
                        // after a no fit or a discard (never after "couldn't finish"), on the account route only
                        if account && !strong && crate::kit::primary_button(ui, &strong_label(strong_price)).clicked() { step = Step::Stronger; }
                        let request = if account && !strong { crate::kit::ghost_button(ui, "Request this figure") } else { crate::kit::primary_button(ui, "Request this figure") };
                        if request.clicked() { step = Step::ToRequest; }
                        if crate::kit::ghost_button(ui, "Close").clicked() { step = Step::Close; }
                    }));
                }
                Flow::Failed { reason } => {
                    ui.horizontal_top(|ui| {
                        if let Some(t) = &orig_tex { picture(ui, "Original (kept)", t, Vec2::new(220.0, 180.0)); }
                        ui.add_space(12.0);
                        ui.vertical(|ui| {
                            ui.add_space(20.0);
                            ui.label(theme::strong("The AI couldn't finish.").size(15.0));
                            ui.add_space(4.0);
                            ui.add(egui::Label::new(theme::muted(reason.as_str()).size(12.0)).wrap());
                            ui.add_space(4.0);
                            ui.add(egui::Label::new(theme::muted("The picture is unchanged. Trying again often works; check Settings → AI if it keeps failing.").size(12.0)).wrap());
                        });
                    });
                    ui.add_space(10.0);
                    ui.horizontal(|ui| right_buttons(ui, |ui| {
                        if crate::kit::primary_button(ui, "Try again").clicked() { step = Step::Retry; }
                        if crate::kit::ghost_button(ui, "Close").clicked() { step = Step::Close; }
                    }));
                }
                Flow::OutOfCredits { reason } => {
                    ui.horizontal_top(|ui| {
                        if let Some(t) = &orig_tex { picture(ui, "Original (kept)", t, Vec2::new(220.0, 180.0)); }
                        ui.add_space(12.0);
                        ui.vertical(|ui| {
                            ui.add_space(20.0);
                            ui.label(theme::strong(vershion_ai_core::OUT_OF_CREDITS).size(15.0));
                            ui.add_space(4.0);
                            ui.add(egui::Label::new(theme::text(BUY_OR_BY_HAND).size(13.0)).wrap());
                            let detail = reason.trim_start_matches(vershion_ai_core::OUT_OF_CREDITS).trim();
                            if !detail.is_empty() {
                                ui.add_space(4.0);
                                ui.add(egui::Label::new(theme::muted(detail).size(12.0)).wrap());
                            }
                            ui.add_space(4.0);
                            ui.add(egui::Label::new(theme::muted("Nothing was charged.").size(12.0)).wrap());
                        });
                    });
                    ui.add_space(10.0);
                    ui.horizontal(|ui| right_buttons(ui, |ui| {
                        if crate::kit::primary_button(ui, "Buy credits").clicked() { step = Step::BuyCredits; }
                        if crate::kit::ghost_button(ui, "Make it editable by hand").clicked() { step = Step::ByHand; }
                        if crate::kit::ghost_button(ui, "Close").clicked() { step = Step::Close; }
                    }));
                }
                Flow::Request { note, error } => {
                    ui.horizontal_top(|ui| {
                        if let Some(t) = &orig_tex { picture(ui, "The picture", t, Vec2::new(200.0, 160.0)); }
                        ui.add_space(12.0);
                        ui.vertical(|ui| {
                            let heading = ui.label(theme::strong("Request this figure").size(15.0));
                            ui.add(egui::Label::new(theme::muted("Ask for a figure like this to be added to the catalog. Say anything that helps, such as what it shows or what students do with it.").size(12.0)).wrap());
                            ui.add_space(6.0);
                            // named by the heading, so a screen reader (and egui 0.37's accessibility check) knows the field
                            ui.add(egui::TextEdit::multiline(note).hint_text("Note for the figure team (optional)").desired_rows(3).desired_width(f32::INFINITY)).labelled_by(heading.id);
                            ui.add_space(2.0);
                            ui.add(egui::Label::new(theme::muted("It goes to the verSHion team from your account: only you and the team see the picture and the question. Signed out, it waits on this computer and goes the next time you sign in.").size(11.0)).wrap());
                            if let Some(e) = error { ui.label(RichText::new(e.as_str()).size(12.0).color(theme::bad())); }
                        });
                    });
                    ui.add_space(10.0);
                    ui.horizontal(|ui| right_buttons(ui, |ui| {
                        if crate::kit::primary_button(ui, "Send request").clicked() { step = Step::SaveRequest; }
                        if crate::kit::ghost_button(ui, "Cancel").clicked() { step = Step::Close; }
                    }));
                }
                Flow::Requested { local } => {
                    let (head, line) = match self.issues.figure_sends.get(local) {
                        Some(crate::share::issues::FigureSend::Sending) => ("Sending your request…".to_string(), "The picture stays as it is.".to_string()),
                        Some(crate::share::issues::FigureSend::Sent(n)) => (
                            "Request sent.".to_string(),
                            format!("It is report #{n} on your Reports page (Account, Reports). You get an email when the figure is in the catalog, and then Make editable with AI redraws this picture for you free, up to 3 times."),
                        ),
                        Some(crate::share::issues::FigureSend::Kept(why)) => ("Request saved on this computer.".to_string(), format!("It is sent the next time you are signed in. The picture stays as it is. ({why})")),
                        None => ("Request saved on this computer.".to_string(), "It is sent the next time you are signed in. The picture stays as it is.".to_string()),
                    };
                    ui.label(theme::strong(head).size(15.0));
                    ui.add(egui::Label::new(theme::muted(line).size(12.0)).wrap());
                    ui.add_space(10.0);
                    ui.horizontal(|ui| right_buttons(ui, |ui| {
                        if crate::kit::primary_button(ui, "Close").clicked() { step = Step::Close; }
                    }));
                }
            }
            step
        });
        // over the editor (see the figure picker)
        ctx.move_to_top(m.response.layer_id);
        let closing = m.should_close();
        match m.inner {
            Step::Continue => flow = self.start_ai_redraw(ctx, false).unwrap_or_else(|reason| Flow::Failed { reason }),
            Step::Retry => {
                let strong = self.ai_redraw.strong;
                flow = self.start_ai_redraw(ctx, strong).unwrap_or_else(|reason| Flow::Failed { reason });
            }
            Step::Stronger => flow = self.start_ai_redraw(ctx, true).unwrap_or_else(|reason| Flow::Failed { reason }),
            Step::Use => {
                if let Flow::Fit { spec, png, .. } = &flow {
                    match crate::store::put_image(png) {
                        Ok(img) => {
                            if let Some(d) = self.qedit.as_mut() {
                                // records the crop as the original (Back to original, Adjust crop)
                                d.replace_with_figure(img, Some(spec.clone()));
                            }
                            self.ai_redraw.strong = false;
                            return;
                        }
                        Err(e) => self.toast_err(format!("Couldn't store the figure: {e}")),
                    }
                }
            }
            Step::Discard => flow = Flow::NoFit { reason: String::new(), discarded: true },
            Step::BuyCredits => {
                // the Account panel (plans and packs); the open question is set aside, unsaved edits and
                // all, and opens again the next time its bank is on screen
                self.ai_redraw.strong = false;
                if let Some(d) = self.qedit.take() {
                    crate::parked::park(&mut self.parked_drafts, d);
                }
                self.account.open();
                self.screen = crate::Screen::Account;
                self.toast("Your question is kept: open its bank again to finish it.");
                return;
            }
            Step::ByHand => {
                // the Make editable workspace, beside the original
                self.ai_redraw.strong = false;
                crate::figuresui::request(ctx, crate::figuresui::REQ_MAKE_EDITABLE);
                return;
            }
            Step::ToRequest => flow = Flow::Request { note: String::new(), error: None },
            Step::SaveRequest => {
                if let Flow::Request { note, error } = &mut flow {
                    match self.save_figure_request(note) {
                        Ok((local, req)) => {
                            // kept here first, then sent; the server's answer takes it out of the queue
                            self.issues.send_figure(local.clone(), &req);
                            flow = Flow::Requested { local };
                        }
                        Err(e) => *error = Some(e),
                    }
                }
            }
            // (a running job is dropped here, which cancels it)
            Step::Cancel | Step::Close => {
                self.ai_redraw.strong = false;
                return;
            }
            Step::None if closing => {
                self.ai_redraw.strong = false;
                return;
            }
            Step::None => {}
        }
        self.ai_redraw.flow = Some(flow);
    }

    /// Longest a redraw may take (the import's own per-figure limit).
    fn ai_redraw_limit() -> std::time::Duration {
        #[cfg(not(target_arch = "wasm32"))]
        {
            crate::ai::figure_clock::per_figure()
        }
        #[cfg(target_arch = "wasm32")]
        {
            std::time::Duration::from_secs(480)
        }
    }

    /// Starts the redraw of the open draft's picture (`strong`: "Try a stronger model").
    fn start_ai_redraw(&mut self, ctx: &egui::Context, strong: bool) -> Result<Flow, String> {
        let route = match self.ai_redraw.route_override {
            Some(RouteKind::Account) => Route::Account(crate::ai::AiCfg::from(&self.settings)),
            Some(RouteKind::OwnKey) => Route::OwnKey(crate::ai::AiCfg::from(&self.settings)),
            None => route_for(&self.settings).map_err(str::to_string)?,
        };
        if strong && route.kind() != RouteKind::Account {
            return Err("A stronger model is offered through the verSHion server only.".into());
        }
        self.ai_redraw.strong = strong;
        let d = self.qedit.as_ref().ok_or("The question is closed.")?;
        let img = d.image.clone().ok_or("The question has no picture.")?;
        let crop = crate::store::read_media(&img.file).ok_or("The picture is missing from the store.")?;
        let req = Request { crop, stem: d.stem.clone(), label: None, route, strong, question: d.qid.clone(), report: None };
        #[cfg(not(target_arch = "wasm32"))]
        {
            let runner = self.ai_redraw.runner.clone().unwrap_or_else(model_runner);
            Ok(Flow::Running(Job::start(req, runner, d.qid.clone(), img.file, ctx)))
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (req, ctx);
            Err("Make editable with AI runs in the desktop app.".into())
        }
    }

    /// Keeps a "Request this figure" for the open draft's picture.
    fn save_figure_request(&mut self, note: &str) -> Result<(Id, crate::store::FigureRequest), String> {
        let d = self.qedit.as_ref().ok_or("The question is closed.")?;
        let crop: ImageRef = d.image.clone().ok_or("The question has no picture.")?;
        let time = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map(|t| t.as_secs() as i64).unwrap_or(0);
        let req = crate::store::FigureRequest { question: d.qid.clone(), crop, stem: d.stem.clone(), note: note.trim().to_string(), time, sent: false };
        let id = crate::store::add_figure_request(&req).map_err(|e| format!("Couldn't keep the request: {e}"))?;
        Ok((id, req))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::figure_agent::{AgentRun, Verdict};
    use serde_json::json;

    fn facts(structure: &str, status: &str, edges: usize, plot: Value) -> Value {
        let edges: Vec<Value> = (0..edges).map(|i| json!({"id": format!("e{i}"), "from": "a", "to": "b", "stroke": "solid"})).collect();
        json!({"structure": structure, "labels": [], "marks": [], "connections": [], "uncertain": [], "plot": plot,
            "topology": {"status": status, "reason": "r", "nodes": [], "edges": edges, "crossings": []}})
    }

    #[test]
    fn the_buttons_carry_their_price_on_the_account_route_only() {
        assert_eq!(button_label(RouteKind::OwnKey, 2), "Make editable with AI");
        assert_eq!(button_label(RouteKind::Account, 3), "Make editable with AI · 3 credits", "the server's price");
        assert_eq!(strong_label(6), "Try a stronger model · 6 credits");
        // prices come from the balance's price list, with the fallbacks before it is read
        let ctx = egui::Context::default();
        assert_eq!(prices(&ctx), (FIGURE_CREDITS, STRONG_CREDITS));
        publish_prices(&ctx, None);
        assert_eq!(prices(&ctx), (2, 5), "the owner's prices until the list is read");
        let listed = crate::share::api::Credits::Counted { purchased: 0, left: 0, allowance: 0, free: None, import_per_page: Some(1), figure_credits: Some(3), strong_credits: Some(6), detail: None };
        publish_prices(&ctx, Some(&listed));
        assert_eq!(prices(&ctx), (3, 6));
        // an out-of-credits refusal is its own outcome
        let broke = crate::figure_agent::AgentRun { error: Some(format!("{} This needs 2 credits; you have 0.", vershion_ai_core::OUT_OF_CREDITS)), ..Default::default() };
        assert!(matches!(decide(&broke, None, false), Outcome::OutOfCredits { .. }));
        let own = route_for(&crate::app::Settings { ai_provider: "ollama".into(), ..Default::default() });
        assert_eq!(own.map(|r| r.kind()).ok(), Some(RouteKind::OwnKey));
        // the account provider while not signed in: a hint, not a route
        let acct = route_for(&crate::app::Settings { ai_provider: "account".into(), ..Default::default() });
        if !crate::ai::account_ai_ready() {
            assert!(acct.unwrap_err().contains("sign in"));
        }
    }

    #[test]
    fn geometry_is_a_complete_straight_inventory_with_nothing_else_named() {
        assert!(is_geometry(Some(&facts("A triangle ABC with a right angle at C and side lengths 3 and 4.", "complete", 3, Value::Null))));
        assert!(is_geometry(Some(&facts("Two parallel lines cut by a transversal, angles 1 to 8 marked.", "complete", 3, Value::Null))));
        assert!(is_geometry(Some(&facts("A horizontal number line from -5 to 5 with a closed dot at 2.", "complete", 1, Value::Null))), "a number line is geometry");
        // not geometry: other figures drawn with straight strokes
        assert!(!is_geometry(Some(&facts("A series circuit with a battery and two resistors.", "complete", 6, Value::Null))));
        assert!(!is_geometry(Some(&facts("A block on an inclined plane with the forces on it.", "complete", 4, Value::Null))));
        assert!(!is_geometry(Some(&facts("A ray diagram for a converging lens.", "complete", 5, Value::Null))));
        // no straight inventory, a plot, an uncertain reading or no reading: not geometry
        assert!(!is_geometry(Some(&facts("A scatter of points on a grid.", "not_applicable", 0, Value::Null))));
        assert!(!is_geometry(Some(&facts("A square.", "complete", 4, json!({"axes": "x and y"})))));
        assert!(!is_geometry(Some(&facts("A quadrilateral with one unreadable corner.", "uncertain", 4, Value::Null))));
        assert!(!is_geometry(None));
    }

    fn run(id: &str, facts: Option<Value>) -> AgentRun {
        let mut r = AgentRun { spec: Some(FigureSpec { id: id.into(), params: Default::default() }), png: Some(vec![1, 2, 3]), note: "n".into(), ..Default::default() };
        r.review = Some(Verdict { matches: true, problems: Vec::new() });
        if let Some(f) = facts {
            r.observation = Some(crate::ai::figure_observation::SourceObservation {
                original_sha256: String::new(), vision_sha256: String::new(), original_size: None, vision_size: None, max_attempts: 1,
                schema: None, prompt: None, replies: Vec::new(), facts: Some(f), error: None, error_stage: None,
            });
        }
        r
    }

    #[test]
    fn only_an_accepted_catalog_figure_is_a_fit() {
        assert!(matches!(decide(&run("scatterplot", None), None, true), Outcome::Fit { .. }), "a catalog generator the checks accept");
        // geometry-diagram only for geometry
        let tri = facts("A triangle with sides labelled a, b and c.", "complete", 3, Value::Null);
        assert!(matches!(decide(&run("geometry-diagram", Some(tri)), None, true), Outcome::Fit { .. }));
        let circuit = facts("A circuit with a battery and a bulb.", "complete", 4, Value::Null);
        assert!(matches!(decide(&run("geometry-diagram", Some(circuit)), None, true), Outcome::NoFit { .. }));
        assert!(matches!(decide(&run("geometry-diagram", None), None, true), Outcome::NoFit { .. }), "no reading: no fit");
        // a run the checks do not accept, a decline, a leak or an error is no fit
        assert!(matches!(decide(&run("scatterplot", None), None, false), Outcome::NoFit { .. }));
        assert!(matches!(decide(&run("scatterplot", None), Some("copied the stem"), true), Outcome::NoFit { .. }));
        let declined = AgentRun { declined: Some("nothing fits".into()), ..Default::default() };
        let Outcome::NoFit { reason } = decide(&declined, None, false) else { panic!() };
        assert!(reason.contains("No figure in the catalog"));
        // a provider or connection error is a failure to finish, not a no fit; the figure's own
        // checks stopping it are a no fit
        let broke = AgentRun { error: Some("The AI answered 502: bad gateway".into()), ..Default::default() };
        let Outcome::Failed { reason } = decide(&broke, None, false) else { panic!("an error is Failed") };
        assert!(reason.contains("502"));
        let refused = AgentRun { error: Some("Source plot contract conflict: the source has points".into()), ..Default::default() };
        assert!(matches!(decide(&refused, None, false), Outcome::NoFit { .. }));
        let out_of_turns = AgentRun { error: Some("the model used all its turns without confirming a final".into()), ..Default::default() };
        assert!(matches!(decide(&out_of_turns, None, false), Outcome::NoFit { .. }));
        let cancelled = AgentRun { error: Some("The AI operation was cancelled.".into()), ..Default::default() };
        let Outcome::NoFit { reason } = decide(&cancelled, None, false) else { panic!() };
        assert_eq!(reason, "Cancelled.");
    }

    #[test]
    fn a_job_reports_its_outcome_and_its_time_limit_cancels_the_runner() {
        let ctx = egui::Context::default();
        let req = Request { crop: vec![], stem: String::new(), label: None, route: Route::OwnKey(crate::ai::AiCfg::default()), strong: false, question: None, report: None };
        let quick: Runner = Arc::new(|_, _| Outcome::NoFit { reason: "none".into() });
        let job = Job::start(req.clone(), quick, None, "f".into(), &ctx);
        let mut out = None;
        for _ in 0..400 {
            out = job.poll(std::time::Duration::from_secs(60));
            if out.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(matches!(out, Some(Outcome::NoFit { .. })));
        // a runner still going past the limit is cancelled and reported as no fit
        let seen = Arc::new(AtomicBool::new(false));
        let s2 = seen.clone();
        let slow: Runner = Arc::new(move |_, cancel: Arc<AtomicBool>| {
            while !cancel.load(Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            s2.store(true, Ordering::Relaxed);
            Outcome::NoFit { reason: "Cancelled.".into() }
        });
        let job = Job::start(req, slow, None, "f".into(), &ctx);
        std::thread::sleep(std::time::Duration::from_millis(10));
        let Some(Outcome::Failed { reason }) = job.poll(std::time::Duration::ZERO) else { panic!("over the limit is a failure to finish") };
        assert!(reason.contains("took longer"));
        for _ in 0..400 {
            if seen.load(Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(seen.load(Ordering::Relaxed), "the runner saw the cancel");
    }
}
