//! Figure agent: a small tool-calling loop that drives the figure engine from a plain request
//! ("a free-body diagram of a 5 kg block on a 30 degree ramp").
//!
//! The model never draws. It picks a generator from [`figures::registry`], fills its parameters,
//! looks at the rendered PNG, and adjusts until the figure fits the request. The reply protocol
//! is one JSON object per turn so any provider works, with or without native tool calling:
//!
//! - `{"tool": "list_figures" | "get_figure" | "render_figure", "args": {...}}` runs a tool.
//! - `{"final": {"id": "...", "params": {...}, "note": "..."}}` ends the run.
//! - `{"cannot": "reason"}` ends the run when no generator can make the request.
//!
//! A reference image (a photo or scan of the figure to reproduce) can ride along with the request;
//! the model then compares each render with it.
//!
//! The loop only needs a [`Chat`] and the registry, so it is a plain function and can later run
//! somewhere other than the desktop app (a Worker relaying tool calls back to a client).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use serde::Serialize;
use serde_json::{Value as Json, json};

use crate::ai::{AiCfg, Turn};
use crate::figures::spec::{flatten_white, spec_for, value_to_json};
use crate::figures::{self, FigureDef, Kind, ParamDef, Params, Subject, Value};
use crate::model::FigureSpec;
mod trace;
mod judge_detail;
mod plot_contract;
mod dash_check;
mod cheap_figure;
mod field_docs;
mod strict_tools;
mod clip_check;
pub(crate) mod prefill;
pub(crate) use cheap_figure::{CheapContext, CAPTION_RULE};
pub use judge_detail::{ImageDerivation,TileDerivation};
pub use trace::{TurnTrace,AttemptTrace,ExecutionTrace};

/// Model calls plus tool calls the loop may spend before giving up.
pub const MAX_STEPS: usize = 8;
/// Schema/capability discovery may reserve a render and final reply, within one shared cap.
const GENERIC_RECOVERY_STEPS: usize = 2;
/// Replies that were not a valid command in a row before the run is abandoned.
const MAX_BAD_REPLIES: usize = 2;

/// `CHEAPIMPORT_FEW_TRIES=1`: attempts at an image-to-figure request. One render+review attempt
/// plus at most one targeted repair attempt told what the reviewer saw (default [`MAX_TRIES`] = 3).
pub const FEW_TRIES_MAX_TRIES: usize = 2;
/// `CHEAPIMPORT_FEW_TRIES=1`: model calls plus tool calls per attempt (default [`MAX_STEPS`] = 8).
/// Five still fits get_figure, render_figure and final with room for one correction render; the
/// shared recovery reserve ([`GENERIC_RECOVERY_STEPS`] = 2) is unchanged, so an attempt makes at
/// most 7 model calls instead of 10.
pub const FEW_TRIES_MAX_STEPS: usize = 5;

/// How many attempts the figure agent makes at a figure, and how many turns each may spend. A run
/// that spends its budget without a figure fails as before, so the original crop is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AgentBudget {
    pub tries: usize,
    pub steps: usize,
    pub recovery: usize,
}
impl AgentBudget {
    /// Today's budget, used whenever `CHEAPIMPORT_FEW_TRIES` is not "1".
    pub const DEFAULT: Self = Self { tries: MAX_TRIES, steps: MAX_STEPS, recovery: GENERIC_RECOVERY_STEPS };
    /// The `CHEAPIMPORT_FEW_TRIES=1` budget.
    pub const FEW: Self = Self { tries: FEW_TRIES_MAX_TRIES, steps: FEW_TRIES_MAX_STEPS, recovery: GENERIC_RECOVERY_STEPS };
    pub fn for_flag(few_tries: bool) -> Self { if few_tries { Self::FEW } else { Self::DEFAULT } }
    /// The budget the `CHEAPIMPORT_FEW_TRIES` flag selects for this process.
    pub fn current() -> Self { Self::for_flag(crate::ai::cheap::cheap_flag(crate::ai::cheap::FEW_TRIES)) }
    /// The hard cap on turns in one attempt, recovery turns included.
    fn cap(&self) -> usize { self.steps + self.recovery }
}

/// One model round trip. A trait so tests (and a future remote host) can stand in for Ollama.
pub trait Chat {
    fn chat(&mut self, turns: &[Turn]) -> Result<String, String>;
    fn take_provider_reply(&mut self) -> Option<Json> { None }
    fn native_tools(&self) -> bool { false }
}

/// Async model seam shared by native and browser runners.
pub trait AsyncChat {
    fn chat(&mut self, turns: &[Turn]) -> impl std::future::Future<Output=Result<String,String>>;
    fn take_provider_reply(&mut self) -> Option<Json> { None }
    fn native_tools(&self) -> bool { false }
}

pub struct ModelChat<'a> {
    pub cfg: &'a AiCfg,
    operation: Option<crate::ai::Started>,
    saved: BTreeMap<usize,Json>,
    provider_reply: Option<Json>,
}
impl<'a> ModelChat<'a> {
    pub fn new(cfg: &'a AiCfg) -> Self { Self { cfg, operation:None, saved:BTreeMap::new(), provider_reply:None } }
    pub async fn chat_async(&mut self, turns: &[Turn]) -> Result<String,String> {
        self.provider_reply = None;
        if self.operation.is_none() && self.cfg.operation.is_none() {
            self.operation=Some(crate::ai::begin_service_async(self.cfg,"figure",0).await?);
        }
        let cfg=self.operation.as_ref().map(|s|&s.cfg).unwrap_or(self.cfg).with_step("agent");
        crate::ai::figure_turn_traced_async(&cfg,turns,&mut self.saved,&mut self.provider_reply).await
    }
}
impl AsyncChat for ModelChat<'_> {
    async fn chat(&mut self, turns: &[Turn]) -> Result<String,String> { self.chat_async(turns).await }
    fn take_provider_reply(&mut self) -> Option<Json> { self.provider_reply.take() }
    fn native_tools(&self) -> bool { self.cfg.native_tools && !matches!(self.cfg.provider.as_str(), "ollama" | "chatgpt") }
}
impl Chat for ModelChat<'_> {
    fn take_provider_reply(&mut self) -> Option<Json> { self.provider_reply.take() }
    fn native_tools(&self) -> bool { self.cfg.native_tools && !matches!(self.cfg.provider.as_str(), "ollama" | "chatgpt") }
    fn chat(&mut self, turns: &[Turn]) -> Result<String,String> {
        #[cfg(not(target_arch="wasm32"))]
        { crate::ai::block_on(self.chat_async(turns)) }
        #[cfg(target_arch="wasm32")]
        { let _=turns; Err("Use the async figure runner in the browser.".into()) }
    }
}

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
struct BlockingChat<'a>(&'a mut dyn Chat);
impl AsyncChat for BlockingChat<'_> {
    async fn chat(&mut self, turns: &[Turn]) -> Result<String,String> { self.0.chat(turns) }
    fn take_provider_reply(&mut self) -> Option<Json> { self.0.take_provider_reply() }
    fn native_tools(&self) -> bool { self.0.native_tools() }
}

/// Runs the very same local tools and rendering loop in a browser future.
pub async fn run_model_async(request: &str, reference: Option<&[u8]>, cfg: &AiCfg) -> AgentRun {
    run_model_for_question_async(request,reference,cfg,"").await
}

/// [`run_model_async`] for a worksheet item whose question text is `question`. The question is
/// used only by `CHEAPIMPORT_LABEL_CHECK` (see [`cheap_figure::CAPTION_RULE`]); with the
/// cheap-import flags off this is [`run_model_async`] exactly.
pub async fn run_model_for_question_async(request: &str, reference: Option<&[u8]>, cfg: &AiCfg, question: &str) -> AgentRun {
    let started=if cfg.operation.is_none() {
        match crate::ai::begin_service_async(cfg,"figure",0).await { Ok(s)=>s,Err(e)=>return AgentRun{error:Some(e),..AgentRun::default()} }
    } else { crate::ai::Started {cfg:cfg.clone(),credits:0,left:None} };
    let mut chat=ModelChat::new(&started.cfg);
    let mut judge=ModelJudge::new(&started.cfg);
    let (vision,observation)=if let Some(source)=reference {
        let (vision,observation)=crate::ai::figure_observation::observe(source,&started.cfg).await;
        // An uncertain reading (the model could not settle a detail) gets one fresh read; any other
        // failure, and a second uncertain reading, stop the figure as before.
        let (vision,observation,first)=if observation.error_stage==Some(crate::ai::figure_observation::ObservationErrorStage::UncertainSource){
            let (v2,o2)=crate::ai::figure_observation::observe(source,&started.cfg).await;(v2,o2,Some(observation))
        }else{(vision,observation,None)};
        if let Some(error)=&observation.error {return AgentRun{error:Some(format!("Source-only figure reading failed: {error}")),observation:Some(observation),first_observation:first,..AgentRun::default()};}
        (Some(vision),Some((observation,first)))
    }else{(None,None)};
    let evidence=observation.as_ref().and_then(|o|o.0.facts.as_ref()).map(|facts|format!("Separate source-only observation, made before a candidate existed (unverified model evidence, not a gold reference): {facts}. Recheck it against the actual source pixels; correct any contradictory observation rather than obeying it. Never infer missing marks or answers."));
    let source_plot=observation.as_ref().and_then(|o|o.0.facts.as_ref()).and_then(|facts|facts.get("plot")).filter(|p|!p.is_null());
    let cheap=CheapContext::new(observation.as_ref().and_then(|o|o.0.facts.as_ref()),&crate::ai::question_lines(question),
        crate::ai::cheap::cheap_flag(crate::ai::cheap::TYPE_IN_CODE),crate::ai::cheap::cheap_flag(crate::ai::cheap::LABEL_CHECK))
        .with_tool_flags(crate::ai::cheap::cheap_flag(crate::ai::cheap::STRICT_TOOLS),crate::ai::cheap::cheap_flag(crate::ai::cheap::FIELD_DOCS))
        .with_input_flags(observation.as_ref().and_then(|o|o.0.facts.as_ref()),crate::ai::cheap::cheap_flag(crate::ai::cheap::PREFILL),crate::ai::cheap::cheap_flag(crate::ai::cheap::GEO_FRIENDLY))
        .with_clip_check(crate::ai::cheap::cheap_flag(crate::ai::cheap::CLIP_CHECK));
    let cheap=CheapContext{catalog_only:started.cfg.catalog_only,..cheap};
    let tries=if reference.is_some(){AgentBudget::current().tries}else{1};
    let mut run=if crate::ai::cheap::cheap_flag(crate::ai::cheap::NO_JUDGE) {
        run_with_retries_context_async::<_,ModelJudge>(request,vision.as_deref(),&mut chat,None,tries,evidence.as_deref(),source_plot,&cheap).await
    } else {
        run_with_retries_context_async(request,vision.as_deref(),&mut chat,Some(&mut judge),tries,evidence.as_deref(),source_plot,&cheap).await
    };
    if let Some((observation,first))=observation {run.observation=Some(observation);run.first_observation=first;}
    run
}

/// One line of the run log shown to the user (and printed by the headless hook).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StepLog {
    pub tool: String,
    pub summary: String,
}

#[derive(Debug, Default)]
pub struct AgentRun {
    pub turns:Vec<TurnTrace>,
    pub attempts:Vec<AttemptTrace>,
    pub selected_attempt:usize,
    pub observation:Option<crate::ai::figure_observation::SourceObservation>,
    /// A first source reading that ended uncertain and was read once more from scratch.
    pub first_observation:Option<crate::ai::figure_observation::SourceObservation>,
    /// Application comparison with unverified source assertions, never a source-fidelity certificate.
    pub source_plot_check:Option<Json>,
    /// The figure the model settled on, ready to store on a question.
    pub spec: Option<FigureSpec>,
    /// That figure rendered, flattened on white.
    pub png: Option<Vec<u8>>,
    /// The model's one-line description of what it made.
    pub note: String,
    pub steps: Vec<StepLog>,
    /// Why there is no `spec`, when there is none.
    pub error: Option<String>,
    /// Set when the model said no generator can make the request (and why).
    pub declined: Option<String>,
    /// What the model said it saw in the reference image, from its first reply (if it was asked).
    pub sees: Option<String>,
    /// How many attempts were made (1 unless [`run_with_retries`] went round again).
    pub tries: usize,
    /// The reviewer's last verdict on `spec`, when a reviewer ran.
    pub review: Option<Verdict>,
    pub judge_turn: Option<TurnTrace>,
}

pub(crate) fn registry() -> &'static [FigureDef] {
    static R: OnceLock<Vec<FigureDef>> = OnceLock::new();
    R.get_or_init(figures::registry)
}

fn find(id: &str) -> Option<&'static FigureDef> {
    registry().iter().find(|d| d.id == id)
}

fn subject_named(s: &str) -> Option<Subject> {
    Subject::ALL.into_iter().find(|x| x.name().eq_ignore_ascii_case(s.trim()))
}

// ---------- tools ----------

/// `id | Title | blurb`, one per line, optionally one subject only.
fn tool_list(args: &Json) -> String {
    let want = args.get("subject").and_then(Json::as_str).and_then(subject_named);
    let mut out = String::new();
    for d in registry() {
        if want.is_some_and(|s| !figures::listed_under(d, s)) {
            continue;
        }
        out.push_str(&format!("{} | {} | {}\n", d.id, d.title, d.blurb));
    }
    if out.is_empty() { "no figures match".to_string() } else { out }
}

fn describe_param(d: &ParamDef) -> String {
    let (ty, range) = match &d.kind {
        Kind::Float { min, max, .. } => ("number", format!("{min}..{max}")),
        Kind::Int { min, max } => ("integer", format!("{min}..{max}")),
        Kind::Bool => ("bool", "true/false".to_string()),
        Kind::Choice(opts) => ("choice", opts.join(" | ")),
        Kind::Text => ("text", String::new()),
        Kind::Long => ("multi-line text", String::new()),
        Kind::List => ("list text", String::new()),
        Kind::Data { columns: 1 } => ("numbers text", "comma separated".to_string()),
        Kind::Data { columns:2 } => ("pairs text", "one x, y per line".to_string()),
        Kind::Data { columns } => ("rows text", format!("{columns} numbers per row")),
        Kind::Color(opts) => ("color", opts.join(" | ")),
    };
    let default = match &d.default {
        Value::S(s) => format!("{s:?}"),
        v => value_to_json(v).to_string(),
    };
    let hint = if d.hint.is_empty() { String::new() } else { format!(" - {}", d.hint) };
    format!("{} ({}): {ty} {range}, default {default}{hint}", d.key, d.label)
}

/// Every figure with its parameters, as `get_figure` shows them (the `VERSHION_FIGURE_CATALOG`
/// hook prints this; handy when writing eval cases).
pub fn catalog_text() -> String {
    registry().iter().map(|d| tool_get(&json!({"id": d.id})).unwrap_or_default()).collect::<Vec<_>>().join("\n")
}

fn tool_get(args: &Json) -> Result<String, String> {
    tool_get_context(args, false)
}

/// The source-copy default belongs to the agent context, not the renderer or Figures tab.
fn source_answer_default(id: &str, has_reference: bool) -> Option<bool> {
    (has_reference && id == "coordinate-grid").then_some(false)
}

fn context_param_defs(d: &FigureDef, has_reference: bool) -> Vec<ParamDef> {
    let mut defs = (d.params)();
    if let Some(default) = source_answer_default(d.id, has_reference) {
        if let Some(p) = defs.iter_mut().find(|p| p.key == "show_answers") {
            p.default = Value::B(default);
        }
    }
    defs
}

fn tool_get_context(args: &Json, has_reference: bool) -> Result<String, String> {
    tool_get_docs(args, has_reference, false)
}

/// [`tool_get_context`], plus with `field_docs` (`CHEAPIMPORT_FIELD_DOCS`) a `rule:` line under
/// each parameter [`field_docs::RULES`] documents and the generator's example params.
fn tool_get_docs(args: &Json, has_reference: bool, field_docs: bool) -> Result<String, String> {
    let id = args.get("id").and_then(Json::as_str).ok_or("get_figure needs args.id")?;
    let d = find(id).ok_or_else(|| format!("no figure with id {id:?}; call list_figures"))?;
    let mut out = format!("{} - {}\n{}\nparams:\n", d.id, d.title, d.blurb);
    for p in context_param_defs(d, has_reference) {
        out.push_str(&format!("  {}\n", describe_param(&p)));
        if field_docs {
            for rule in field_docs::rules(d.id, p.key) {
                out.push_str(&format!("    rule: {rule}\n"));
            }
        }
    }
    if let Some(example) = field_docs.then(|| field_docs::example(d.id)).flatten() {
        out.push_str(&format!("example params (generic, not any source's values): {example}\n"));
    }
    if source_answer_default(id, has_reference).is_some() {
        out.push_str("\nSource-copy context: show_answers defaults to false when omitted, null or invalid. An explicit boolean value is preserved. This is also the effective default in previews and the final saved spec; it does not change other supplied content or shading controls.\n");
    }
    if source_geometry_candidate(id) {
        out.push_str("\nSource-copy alternative: geometry-diagram draws explicit editable 2D geometry and projected solids with arbitrary vertex/side labels, independent visible/hidden edges, full or partial ellipses, colored marks, dimensions and curved arrow leaders. If this specialized schema cannot preserve the source's given labels, markers, topology, placement or projection, call get_figure for geometry-diagram before rendering a compromise or saying unsupported. right-triangle-trig deliberately uses opposite/adjacent/hypotenuse names; a plain printed triangle can use triangle's name_a/name_b/name_c or geometry-diagram.\n");
    }
    Ok(out)
}

/// [`tool_get_docs`] for the agent loop: plus, with `CHEAPIMPORT_GEO_FRIENDLY`, the friendly
/// geometry-diagram input, and with `CHEAPIMPORT_PREFILL`, this generator's starting values.
/// With both off it is [`tool_get_docs`] exactly.
fn tool_get_cheap(args: &Json, has_reference: bool, cheap: &CheapContext) -> Result<String, String> {
    let mut out = tool_get_docs(args, has_reference, cheap.field_docs)?;
    let id = args.get("id").and_then(Json::as_str).unwrap_or("");
    if cheap.catalog_only {
        // "Make editable with AI": no pointer from a catalog generator to the freeform renderer,
        // and the catalog generator is preferred over matching small styling
        if let Some(i) = out.find("\nSource-copy alternative:") {
            let end = out[i + 1..].find('\n').map(|e| i + 1 + e).unwrap_or(out.len());
            out.replace_range(i..end, "");
        }
        if id != "geometry-diagram" {
            out.push_str("\nCatalog only: draw the source with a catalog generator such as this one even when small styling cannot match exactly (colors, arrowheads, marker size, grid weight); keep every printed value, label and scale. geometry-diagram is only for real geometry figures (shapes, angles, triangles, constructions, number lines), never for a graph, chart, table or apparatus.\n");
        }
    }
    if cheap.geo_friendly && id == "geometry-diagram" {
        out.push_str(figures::geometry_diagram::friendly::DOC);
    }
    if let Some(text) = cheap.prefill.as_ref().and_then(|p| prefill::starting_text(id, has_reference, p)) {
        out.push_str(&text);
    }
    Ok(out)
}

/// `CHEAPIMPORT_GEO_FRIENDLY`: in a geometry-diagram render or final, a diagram the strict parser
/// refuses is rewritten into its canonical form (see [`figures::geometry_diagram::friendly`]).
/// A diagram that already parses is left byte-for-byte as sent. Returns the reply listing every
/// remaining problem when the diagram still cannot be drawn; the command is then not run.
fn geo_friendly_command(cmd: &mut Json, has_reference: bool) -> Option<String> {
    use figures::geometry_diagram::{self as geo, friendly};
    let args = if cmd.get("final").is_some() { cmd.get_mut("final") }
        else if cmd.get("tool").and_then(Json::as_str) == Some("render_figure") { cmd.get_mut("args") } else { None }?;
    if args.get("id").and_then(Json::as_str) != Some("geometry-diagram") { return None; }
    let d = find("geometry-diagram")?;
    let params = args.get("params")?.clone();
    let raw = params.get("diagram")?.clone();
    if geo::validate(&build_params_context(d, &params, has_reference).0).is_ok() { return None; }
    let value = match &raw {
        Json::String(s) => match serde_json::from_str::<Json>(s) {
            Ok(v) => v,
            Err(e) => return Some(friendly::errors_reply(&[format!("diagram: not valid JSON ({e}); send the diagram as a JSON object, with double quotes")])),
        },
        Json::Object(_) => raw.clone(),
        other => return Some(friendly::errors_reply(&[format!("diagram: expected a JSON object such as {{\"nodes\": {{\"A\": [x, y]}}, \"segments\": [...]}}, got {}", brief(&other.to_string(), 80))])),
    };
    let (canonical, mut errors) = friendly::normalize(&value);
    let mut over = params.clone();
    over["diagram"] = canonical.clone();
    errors.extend(friendly::check(&build_params_context(d, &over, has_reference).0));
    if !errors.is_empty() { return Some(friendly::errors_reply(&errors)); }
    args["params"]["diagram"] = canonical;
    None
}

fn source_geometry_candidate(id: &str) -> bool {
    matches!(id,"triangle"|"rectangle"|"parallelogram"|"trapezoid"|"kite"|"regular-polygon"|"angles"|"parallel-lines"|"cylinder"|"prism"|"cone"|"pyramid"|"sphere"|"right-triangle-trig"|"composite-shape")
}

/// Starts from the figure's opening state, then applies `over` (a JSON object) coerced to each
/// parameter's own type and clamped to its range. Returns the params and what could not be applied.
#[cfg_attr(not(test), allow(dead_code))]
fn build_params(d: &FigureDef, over: &Json) -> (Params, Vec<String>) {
    build_params_context(d, over, false)
}

fn build_params_context(d: &FigureDef, over: &Json, has_reference: bool) -> (Params, Vec<String>) {
    let defs = context_param_defs(d, has_reference);
    let mut p = figures::start_params(d);
    if let Some(default) = source_answer_default(d.id, has_reference) {
        p.set_b("show_answers", default);
    }
    let mut notes = Vec::new();
    let Some(obj) = over.as_object() else {
        if !over.is_null() {
            notes.push("params must be a JSON object".to_string());
        }
        return (p, notes);
    };
    let mut asked: BTreeMap<&str, &Json> = BTreeMap::new();
    for (k, v) in obj {
        let Some(def) = defs.iter().find(|x| x.key == k) else {
            notes.push(format!("unknown param {k:?} ignored"));
            continue;
        };
        let coerced = match (&def.default, v) {
            (Value::F(_), Json::Number(n)) => n.as_f64().map(Value::F),
            (Value::I(_), Json::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f.round() as i64)).map(Value::I),
            (Value::B(_), Json::Bool(b)) => Some(Value::B(*b)),
            (Value::S(_), Json::String(s)) => Some(Value::S(s.clone())),
            // Structured diagram parameters remain editable JSON text in the common editor.
            // Accept an object from a tool call without making the model double-escape it.
            (Value::S(_), Json::Object(_)) if matches!(def.kind, Kind::Long) => Some(Value::S(v.to_string())),
            (Value::S(_), Json::Array(a)) if matches!(def.kind,Kind::Data{columns} if columns>1) && a.iter().all(Json::is_array) => Some(Value::S(a.iter().map(|row|row.as_array().unwrap().iter().map(|x|x.as_str().map(str::to_string).unwrap_or_else(||x.to_string())).collect::<Vec<_>>().join(", ")).collect::<Vec<_>>().join("\n"))),
            // Lists the model wrote as JSON arrays: the engine parses comma-separated text.
            (Value::S(_), Json::Array(a)) => Some(Value::S(
                a.iter().map(|x| x.as_str().map(str::to_string).unwrap_or_else(|| x.to_string())).collect::<Vec<_>>().join(", "),
            )),
            (Value::S(_), Json::Number(n)) => Some(Value::S(n.to_string())),
            _ => None,
        };
        match coerced {
            Some(c) => {
                p.0.insert(def.key.to_string(), c);
                asked.insert(def.key, v);
            }
            None => notes.push(format!("param {k:?} has the wrong type (expected {}), kept the default", describe_param(def))),
        }
    }
    p.normalize(&defs, false);
    for (k, want) in asked {
        let got = value_to_json(&p.0[k]);
        let same = match (want.as_f64(), got.as_f64()) {
            (Some(a), Some(b)) => (a - b).abs() < 1e-9,
            _ => want == &got || matches!(want, Json::Array(_)) || (want.is_object() && got.as_str().and_then(|s| serde_json::from_str::<Json>(s).ok()).as_ref() == Some(want)),
        };
        if !same {
            notes.push(format!("param {k:?}: asked {want}, used {got} (out of range or not an option)"));
        }
    }
    (p, notes)
}

struct Rendered {
    spec: FigureSpec,
    png: Vec<u8>,
    notes: Vec<String>,
    geometry:Option<figures::geometry_diagram::SemanticReport>,
    drawing:Option<Json>,
    /// The SVG the PNG was made from (read by `CHEAPIMPORT_STRICT_TOOLS`' render echo).
    svg:String,
    /// `CHEAPIMPORT_CLIP_CHECK`: the ink this render cuts off at the canvas edge, when it does.
    clip:Option<figures::clip::Report>,
    /// `CHEAPIMPORT_CLIP_CHECK`: what the automatic canvas refit changed, when this is one.
    refit:Option<String>,
}

fn render(id: &str, over: &Json) -> Result<Rendered, String> {
    render_context(id, over, false)
}

fn render_context(id: &str, over: &Json, has_reference: bool) -> Result<Rendered, String> {
    let d = find(id).ok_or_else(|| format!("no figure with id {id:?}; call list_figures"))?;
    let (p, notes) = build_params_context(d, over, has_reference);
    if id == "geometry-diagram" { figures::geometry_diagram::validate(&p)?; }
    if id == "polar-grid" { figures::polar::validate(&p)?; }
    if id == "direction-field" { figures::direction_field::validate(&p)?; }
    let geometry=if id=="geometry-diagram"{Some(figures::geometry_diagram::semantic_report(&p)?)}else{None};
    let (svg,drawing) = draw(d,&p);
    figures::science::validate_output(d.id, &p, &svg)?;
    if drawing.as_ref().is_some_and(|d|d["status"]=="unsupported_request"){
        return Err(format!("The requested drawing cannot be rendered safely: {}. Reduce the axis extension or grid-step/window ratio.",drawing.as_ref().unwrap()["reason"].as_str().unwrap_or("unsupported native request")));
    }
    let svg=if drawing.is_some(){figures::svg::annotate(&svg,d.title,d.blurb)}else{svg};
    let png = figures::to_png(&svg, 1.0).map_err(|e| format!("render failed: {e}"))?;
    let png = flatten_white(&png).unwrap_or(png);
    Ok(Rendered { spec: spec_for(d.id, &p), png, notes,geometry,drawing,svg,clip:None,refit:None })
}

/// The SVG a render draws, with the native diagnostics of the generators that report them.
fn draw(d:&FigureDef,p:&Params)->(String,Option<Json>){
    match d.id {
        "coordinate-grid" => { let (svg,report)=figures::math::grid_render_with_diagnostics(p); (svg,Some(report)) },
        "scatterplot" => { let (svg,report)=figures::stats::scatter::render_with_diagnostics(p); (svg,Some(report)) },
        "direction-field" => { let (svg,report)=figures::direction_field::render_with_diagnostics(p); (svg,Some(report)) },
        _ => (d.svg(p),None),
    }
}

/// The text a saved figure draws (its SVG `<text>` elements), for `CHEAPIMPORT_LABEL_CHECK`.
fn spec_texts(spec:&FigureSpec)->Vec<String>{
    find(&spec.id).map(|d|cheap_figure::svg_texts(&draw(d,&figures::spec::params_from_spec(d,spec)).0)).unwrap_or_default()
}

fn geometry_warnings(r:&Rendered)->String{r.geometry.as_ref().filter(|g|!g.warnings.is_empty()).map(|g|format!(" Geometry checks to resolve against the source: {}",g.warnings.join(" "))).unwrap_or_default()}

const SOURCE_PLOT_CONFLICT: &str = "Source plot contract conflict:";

/// The judge's last word in "Make editable with AI" (catalog only): the teacher reviews style, so
/// only a change of meaning is a mismatch. It overrides the style rules above for this mode.
const JUDGE_STYLE_WAIVED: &str = " THIS FIGURE IS FOR A TEACHER WHO REVIEWS IT BEFORE USE, AND STYLE IS ALLOWED TO DIFFER. This overrides every style rule above: axis arrowheads (present, absent or a different kind), an axis tail past the last gridline, line weight, colours, marker shape and size, grid line weight, colour or spill, font, and small shifts of layout or position are NOT mismatches. Reject only a change of meaning: a missing, extra or moved data point, curve or shape; a missing or wrong axis label, title, label or value; a wrong scale, tick value, range or unit; or any added content (a title, caption, answer, solution mark or extra point).";

/// `relax` ("Make editable with AI", catalog only): style differences are waived, meaning still
/// blocks (see [`plot_contract::weight`]).
fn source_plot_check(id:&str,r:&Rendered,source:Option<&Json>,relax:bool)->Option<Json>{
    let source=source.filter(|v|!v.is_null())?;
    let mut check=serde_json::to_value(plot_contract::check(source,id,r.drawing.as_ref())).unwrap_or_else(|e|json!({"status":"error","issues":[{"feature":"application_check","detail":format!("The source/drawing check could not be recorded: {e}")}]}));
    if relax { plot_contract::waive_style(&mut check); }
    check["generator"]=json!(id);
    check["preview_png_sha256"]=json!(trace::digest(&r.png));
    check["preview_spec_sha256"]=json!(trace::digest(&serde_json::to_vec(&r.spec).unwrap_or_default()));
    check["source_assertions_unverified"]=json!(true);
    Some(check)
}

/// Defects measured on a final geometry diagram that no note can excuse: a minus sign drawn on a
/// line. (A solid gray edge over source dashes is corrected instead, by [`with_measured_dashes`].)
fn binding_conflicts(r: &Rendered, reference: Option<&[u8]>) -> Vec<String> {
    if r.spec.id != "geometry-diagram" {
        return Vec::new();
    }
    let _ = reference;
    let p = figures::params_from_json(&figures::geometry_diagram::def(), &serde_json::to_value(&r.spec.params).unwrap_or_default());
    figures::geometry_diagram::hidden_minus_signs(&p).unwrap_or_default()
}

/// A geometry diagram whose negative labels have their minus sign drawn on a line, with those
/// labels given a white backing and rendered again (holdout v14 and R36: the model could not
/// move a "-1" off its grid line within its turns, so a correct graph stayed a crop).
fn with_clear_minus_signs(r: Rendered, has_reference: bool) -> (Rendered, Vec<String>) {
    if r.spec.id != "geometry-diagram" {
        return (r, Vec::new());
    }
    let p = figures::params_from_json(&figures::geometry_diagram::def(), &serde_json::to_value(&r.spec.params).unwrap_or_default());
    let hidden = figures::geometry_diagram::hidden_minus_labels(&p).unwrap_or_default();
    if hidden.is_empty() {
        return (r, Vec::new());
    }
    let Some(raw) = r.spec.params.get("diagram") else { return (r, Vec::new()) };
    let as_text = raw.is_string();
    let Some(mut diagram) = (match raw { Json::String(s) => serde_json::from_str::<Json>(s).ok(), other => Some(other.clone()) }) else { return (r, Vec::new()) };
    let Some(labels) = diagram.get_mut("labels").and_then(Json::as_array_mut) else { return (r, Vec::new()) };
    let mut notes = Vec::new();
    for (i, _) in &hidden {
        if let Some(label) = labels.get_mut(*i) {
            label["halo"] = Json::Bool(true);
            notes.push(format!("Label {} sits on a line; drawn with a white backing so its minus sign shows.", label["text"]));
        }
    }
    let mut params: serde_json::Map<String, Json> = r.spec.params.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    params.insert("diagram".into(), if as_text { Json::String(diagram.to_string()) } else { diagram });
    match render_context("geometry-diagram", &Json::Object(params), has_reference) {
        Ok(fixed) => (fixed, notes),
        Err(_) => (r, Vec::new()),
    }
}

/// Vertex labels whose letter case differs from the vertex they name: a one-letter label that sits
/// clearly nearest a node named with the same letter in the other case, on a drawing whose other
/// vertex labels match their node names exactly. The model read the vertex (it named the node "Y")
/// and then typed the label in the wrong case (rounds 48 and 53, trigonometry-ratios #18: "y").
/// Returns (label index, the node's name).
fn vertex_label_case_fixes(diagram: &Json) -> Vec<(usize, String)> {
    let Some(nodes) = diagram.get("nodes").and_then(Json::as_object) else { return Vec::new() };
    let at = |v: &Json| -> Option<(f64, f64)> { let a = v.as_array()?; Some((a.first()?.as_f64()?, a.get(1)?.as_f64()?)) };
    let points: Vec<(&String, (f64, f64))> = nodes.iter().filter_map(|(k, v)| Some((k, at(v)?))).collect();
    let Some(labels) = diagram.get("labels").and_then(Json::as_array) else { return Vec::new() };
    let text = |l: &Json| l.get("text").and_then(Json::as_str).unwrap_or("").to_string();
    // Another vertex label already matches its node's name exactly.
    if !labels.iter().any(|l| { let t = text(l); t.chars().count() == 1 && nodes.contains_key(&t) }) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (i, l) in labels.iter().enumerate() {
        let t = text(l);
        let mut chars = t.chars();
        let (Some(c), None) = (chars.next(), chars.next()) else { continue };
        if !c.is_ascii_alphabetic() || nodes.contains_key(&t) { continue; }
        let other: String = if c.is_ascii_uppercase() { c.to_ascii_lowercase() } else { c.to_ascii_uppercase() }.to_string();
        if !nodes.contains_key(&other) { continue; }
        let offset = l.get("offset").and_then(at).unwrap_or((0.0, 0.0));
        let anchor = match (l.get("node").and_then(Json::as_str), l.get("at").and_then(at)) {
            (Some(n), _) => match nodes.get(n).and_then(at) { Some(p) => (p.0 + offset.0, p.1 + offset.1), None => continue },
            (None, Some(p)) => (p.0 + offset.0, p.1 + offset.1),
            _ => continue,
        };
        let mut by_distance: Vec<(f64, &String)> = points.iter().map(|(k, p)| ((p.0 - anchor.0).hypot(p.1 - anchor.1), *k)).collect();
        by_distance.sort_by(|a, b| a.0.total_cmp(&b.0));
        let clearly_nearest = by_distance.len() == 1 || by_distance[0].0 < by_distance[1].0 * 0.6;
        if clearly_nearest && *by_distance[0].1 == other {
            out.push((i, other));
        }
    }
    out
}

/// A geometry diagram with each vertex label in its node's letter case, rendered again.
fn with_vertex_label_case(r: Rendered, has_reference: bool) -> (Rendered, Vec<String>) {
    if r.spec.id != "geometry-diagram" {
        return (r, Vec::new());
    }
    let Some(raw) = r.spec.params.get("diagram") else { return (r, Vec::new()) };
    let as_text = raw.is_string();
    let Some(mut diagram) = (match raw { Json::String(s) => serde_json::from_str::<Json>(s).ok(), other => Some(other.clone()) }) else { return (r, Vec::new()) };
    let fixes = vertex_label_case_fixes(&diagram);
    if fixes.is_empty() {
        return (r, Vec::new());
    }
    let mut notes = Vec::new();
    for (i, name) in &fixes {
        if let Some(label) = diagram.get_mut("labels").and_then(Json::as_array_mut).and_then(|a| a.get_mut(*i)) {
            notes.push(format!("Vertex label {} written as {name:?}, the case of the vertex it names.", label["text"]));
            label["text"] = Json::String(name.clone());
        }
    }
    let mut params: serde_json::Map<String, Json> = r.spec.params.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    params.insert("diagram".into(), if as_text { Json::String(diagram.to_string()) } else { diagram });
    match render_context("geometry-diagram", &Json::Object(params), has_reference) {
        Ok(fixed) => (fixed, notes),
        Err(_) => (r, Vec::new()),
    }
}

/// A geometry diagram with every solid gray edge the reference measures dashed set dashed and
/// rendered again, with a note per edge. Unchanged (and no notes) when nothing is measured.
fn with_measured_dashes(r: Rendered, reference: Option<&[u8]>, has_reference: bool) -> (Rendered, Vec<String>) {
    if r.spec.id != "geometry-diagram" {
        return (r, Vec::new());
    }
    let Some(src) = reference else { return (r, Vec::new()) };
    let mut params = r.spec.params.clone();
    let mut notes = Vec::new();
    // Both directions: solid gray over source dashes becomes dashed, and a dashed edge over an
    // unbroken source stroke becomes solid.
    if let Some((p, n)) = dash_check::dashed_corrections(&params, src) {
        params = p;
        notes.extend(n);
    }
    if let Some((p, n)) = dash_check::solid_corrections(&params, src) {
        params = p;
        notes.extend(n);
    }
    if notes.is_empty() {
        return (r, Vec::new());
    }
    match render_context("geometry-diagram", &Json::Object(params.into_iter().collect()), has_reference) {
        Ok(fixed) => (fixed, notes),
        Err(_) => (r, Vec::new()),
    }
}

/// A judge problem that is about dash style alone: it names dashes, and nothing else a figure can
/// get wrong (labels, values, marks, positions, missing or extra parts). Whether the styles are
/// right is then settled by the pixel measurement, not by this wording.
fn dash_style_only(problem: &str) -> bool {
    let p = problem.to_lowercase();
    let about_dashes = p.contains("dash");
    let other = ["label", "missing", "extra", "absent", "omit", "arc", "tick", "arrow", "value", "number", "measure", "misplac", "moved", "shift", "position", "length", "angle", "orientation", "rotat", "mirror", "curve", "color", "colour", "text", "caption", "title", "unit", "scale"]
        .iter()
        .any(|w| p.contains(w));
    about_dashes && !other
}

/// Evidence for overruling a source-comparison rejection: a geometry diagram whose every judge
/// problem is about dash style, and whose line styles the source pixels confirm stroke by stroke.
fn measured_styles_overrule(spec: &FigureSpec, verdict: &Verdict, reference: Option<&[u8]>) -> Option<String> {
    if spec.id != "geometry-diagram" || verdict.problems.is_empty() || !verdict.problems.iter().all(|p| dash_style_only(p)) {
        return None;
    }
    dash_check::strokes_confirmed(&spec.params, reference?)
}

fn source_plot_conflict(check:&Json)->Option<String>{
    let issues=check.get("issues")?.as_array()?;
    if issues.is_empty(){return None}
    let why=issues.iter().take(8).map(|i|i.get("detail").and_then(Json::as_str).map(str::to_owned).unwrap_or_else(||i.to_string())).collect::<Vec<_>>().join("; ");
    Some(format!("{SOURCE_PLOT_CONFLICT} {why}"))
}

fn render_feedback_with_contract(id:&str,r:&Rendered,source:Option<&Json>)->String {
    render_feedback_relaxed(id,r,source,false)
}

/// [`render_feedback_with_contract`], with style differences waived when `relax`.
fn render_feedback_relaxed(id:&str,r:&Rendered,source:Option<&Json>,relax:bool)->String {
    let mut t = format!("Rendered {id}. Values used: {}.", serde_json::to_string(&r.spec.params).unwrap_or_default());
    if r.notes.is_empty() {
        t.push_str(" Every value was applied as asked.");
    } else {
        t.push_str(&format!(" Problems: {}.", r.notes.join("; ")));
    }
    if let Some(g) = &r.geometry {
        t.push_str(&format!("\nAuthored geometry semantics (not a source-match verdict): {}. Conditional warnings do not alter coordinates or marks. Check this incidence/sector/mark inventory against the source before finishing.",serde_json::to_string(g).unwrap_or_default()));
    }
    if let Some(report) = &r.drawing {
        let size=image::ImageReader::new(std::io::Cursor::new(&r.png)).with_guessed_format().ok().and_then(|r|r.into_dimensions().ok()).map(|(w,h)|[w,h]);
        let evidence=json!({"generator":id,"preview_png_sha256":trace::digest(&r.png),"preview_size":size,"drawing":report});
        t.push_str(&format!("\nCandidate drawing diagnostics for this preview ONLY, not source evidence or a source-match verdict: {}. These describe emitted native geometry; raster visibility and source fidelity require the actual images. Compare the reported grid/axis overhangs, arrow choices and marker clearances with the source, and adjust only when the source supports it.",evidence));
        if id=="direction-field" {
            t.push_str(" Field diagnostics describe clipping of this candidate's actual authored marks. The field_clip_padding report gives the total SVG-pixel margin and additional room needed to retain those same centerlines or conservative round-cap envelopes; it is not a source measurement. If the source shows whole supplied marks, use enough explicit field_clip_padding to retain their endpoints and caps, then inspect the new preview at all four borders. A positive padding value alone does not prove the marks are whole. Do not widen the axes to repair clipping: Column directions samples rows from ymin/ymax, so that can add source-absent rows. If the required margin exceeds the supported limit or canvas, report the actual limitation rather than silently shortening marks. The source may intentionally clip marks, so these numbers are advisory: never an instruction to expand automatically, and not a source verdict.");
        }
    }
    if let Some(check)=source_plot_check(id,r,source,relax){
        t.push_str(&format!("\nApplication check of unverified source-only plot assertions against this candidate: {check}. Known contradictions prevent finishing; unsupported checks are not a source match. Recheck the original pixels. Correct a real difference, or decline with the source-reading problem rather than inventing a compliant picture."));
        if relax {
            t.push_str(" In this mode style differences (axis arrowheads or plain ends, axis tails past the grid, grid spill, line weight, colours, marker style, font, small shifts) are allowed and listed as waived_style; the teacher reviews style. Keep every point, curve, label, title, scale, tick value and unit, and add nothing.");
        }
    }
    t
}

/// Renders a figure from JSON params the way a tool call does; the eval uses it to draw reference images.
pub(crate) fn render_png(id: &str, over: &Json) -> Result<(FigureSpec, Vec<u8>), String> {
    render(id, over).map(|r| (r.spec, r.png))
}

#[cfg_attr(not(test), allow(dead_code))]
fn render_args(args: &Json) -> Result<Rendered, String> {
    render_args_context(args, false)
}

fn render_args_context(args: &Json, has_reference: bool) -> Result<Rendered, String> {
    let id = args.get("id").and_then(Json::as_str).ok_or("render_figure needs args.id")?;
    render_context(id, args.get("params").unwrap_or(&Json::Null), has_reference)
}

/// `CHEAPIMPORT_STRICT_TOOLS`: why a render or final of `args` (`{"id", "params"}`) must not be
/// drawn: a parameter value the generator would not apply exactly as sent, or a spec equal to one
/// the reviewer rejected in an earlier attempt. `None` lets it through, including an unknown id,
/// which the normal path reports.
fn strict_refusal(args: &Json, has_reference: bool, rejected: &[(FigureSpec, Vec<String>)]) -> Option<String> {
    let id = args.get("id").and_then(Json::as_str)?;
    let d = find(id)?;
    let over = args.get("params").unwrap_or(&Json::Null);
    let issues = strict_tools::param_issues(&context_param_defs(d, has_reference), over);
    if !issues.is_empty() {
        return Some(strict_tools::params_refusal(id, &issues));
    }
    let spec = spec_for(d.id, &build_params_context(d, over, has_reference).0);
    rejected.iter().find(|(s, _)| *s == spec).map(|(_, problems)| strict_tools::repeat_refusal(id, problems))
}

/// `CHEAPIMPORT_STRICT_TOOLS`: in a render or final command, numbers sent to text or choice
/// parameters become the text the renderer reads them as (see [`strict_tools::numbers_as_text`]).
fn strict_numbers_as_text(cmd: &mut Json, has_reference: bool) {
    let args = if cmd.get("final").is_some() { cmd.get_mut("final") }
        else if cmd.get("tool").and_then(Json::as_str) == Some("render_figure") { cmd.get_mut("args") } else { None };
    let Some(args) = args else { return };
    let Some(d) = args.get("id").and_then(Json::as_str).and_then(find) else { return };
    if let Some(params) = args.get_mut("params") {
        strict_tools::numbers_as_text(&context_param_defs(d, has_reference), params);
    }
}

/// `CHEAPIMPORT_STRICT_TOOLS`: the render echo appended to a render reply, else nothing.
fn render_echo_text(r: &Rendered, cheap: &CheapContext) -> String {
    if !cheap.strict_tools { return String::new(); }
    let echo = strict_tools::render_echo(&r.svg);
    if echo.is_empty() { String::new() } else { format!("\n{echo}") }
}

// ---------- the loop ----------

const PROVIDED_FIELD_BORDERS: &str = "For a supplied short-segment field, preserve each whole provided segment, its endpoints and the gaps between marks, including the outer rows and columns at all four borders (left, right, top and bottom). Half-segments, clipped field marks, missing outer rows or changed endpoints are material mismatches, not cosmetic styling of an unlabelled axis tail. Inspect the full source and candidate at every border; do not infer an equation or complete unreadable marks.";

const GEOMETRY_STROKE_CHECK: &str = "Inspect the actual stroke pattern of EVERY internal and outer geometry edge, including faint gray edges. Gray or thin is a color/weight, not a dash pattern: a source stroke with visible gaps must stay dashed/dotted, and a continuous gray line is not an equivalent hidden edge. Trace each interior branch all the way to its source junction. A small visible gap between a branch endpoint and its host side changes connectivity. Candidate proximity and stroke inventories describe only the candidate; independently check the source before deciding whether a close endpoint should join or stay separate. Never snap a source nonjoining crossing or fill an unseen edge. Edge by edge: for every source edge drawn dashed or dotted, find the same edge in image 1 and confirm it is dashed or dotted there too; a source-hidden edge drawn solid, even in gray, or a solid source edge drawn dashed, is a mismatch. For every arrowhead and every parallel-mark chevron, compare the direction it points with the source: a reversed arrow or chevron is a mismatch even when the count is right.";

#[cfg(test)]
fn system_prompt(has_reference: bool, native_tools: bool) -> String {
    system_prompt_steps(has_reference, native_tools, MAX_STEPS)
}

/// [`system_prompt`] stating a turn budget of `steps`; with [`MAX_STEPS`] it is that prompt exactly.
fn system_prompt_steps(has_reference: bool, native_tools: bool, steps: usize) -> String {
    let mut catalog = String::new();
    for d in registry() {
        catalog.push_str(&format!("{} | {}\n", d.id, d.title));
    }
    let protocol = if native_tools {
        "Use exactly one NATIVE FUNCTION TOOL CALL per turn, with arguments matching its schema. \
Use list_figures to discover generators, get_figure to inspect one, and render_figure to see its preview. \
Finish through finish_figure with id, params and a short note; decline through cannot_make_figure \
with a specific reason if you cannot faithfully satisfy the request. Put the first source observation \
in the optional sees argument of your first tool call. Do not emit prose, JSON commands in message \
content, a final JSON object, or multiple calls. params is a JSON OBJECT, never a string containing JSON. \
For geometry-diagram prefer a nested diagram object inside params, so no second layer of escaping is needed. \
Tool execution results and preview images follow each call."
    } else {
        "Reply with exactly one JSON object per turn, nothing else.\n\
Run a tool:  {\"tool\": \"<name>\", \"args\": {...}}\n\
  list_figures  args: {\"subject\": \"Physics|Biology|Chemistry|Math\"} (optional) - id | title | blurb\n\
  get_figure    args: {\"id\": \"...\"} - the parameters, ranges and defaults\n\
  render_figure args: {\"id\": \"...\", \"params\": {...}} - draws it and shows you the picture\n\
Finish:      {\"final\": {\"id\": \"...\", \"params\": {...}, \"note\": \"one sentence\"}}\n\
Give up:     {\"cannot\": \"why no generator here can make this\"}"
    };
    let range_rule = if has_reference {
        "Source givens must not be substituted or rounded to fit a generator. If its range cannot preserve a visible given, inspect an explicit renderer that can; otherwise decline with the precise limitation. A clean editable schematic may simplify shading, background color, texture, hatching, and decorative housing or hardware that carries no given, and may draw a pictured object or organism that has a printed name as a simple outline with that name. Copy every printed label and unit exactly as printed, including an abbreviation ('Temp.' stays 'Temp.', never spelled out) and the unit symbol the source prints (mL is not cm³). Read each operator literally: ÷ (a bar with a dot above and below) is not +, and × is not x. If the rendered schematic preserves the readable scales, subdivisions, values, units, pointer positions, labels, and meaningful connections, those cosmetic differences are not a reason to decline. Keep caption and response-line ink included inside the source crop where it conveys part of the task. Numbers or words printed beside the rows or parts of the drawing (row numbers, numbered leaders), a line of text printed inside it, and numbered answer lines at the ends of its leaders are labels: draw each of them. So is every blank answer line printed inside the drawing, numbered or not (beside an arrow, above or below a part). Place each pointer, level, meniscus or rider exactly where the source shows it, including between two graduations (half a graduation counts); never round it onto the nearest line. Never finish with a note that admits a printed line, segment, label or value is missing or left to a gridline: draw it (switch to a generator that can) or decline."
    } else {
        "If a request asks for a value beyond a generator's range, use the nearest allowed value and name both the requested and used values in the note. Say cannot when no generator can make the requested kind of figure; never force a misleading figure."
    };
    let mut p = format!(
        "You make figures for exam questions by driving a figure generator. You cannot draw; you \
choose a generator and set its parameters.\n\n{protocol}\n\n\
Rules:\n\
- Inspect get_figure for each generator before its first render, including a switch to another id. Use only ids from the catalog and parameter keys from its own get_figure. Never invent either.\n\
- Pick the generator whose own parameters cover what the request asks for (a ramp problem needs a \
ramp angle and force toggles, not a generic diagram you would have to bend). Read get_figure for \
the likely candidates before choosing, and prefer one that fits directly.\n\
- Set only the parameters the request needs; the rest keep their defaults. Quantities in the \
request (angles, lengths, counts) must appear in the parameters, in the units the parameter uses.\n\
- After each render_figure you get the picture and a list of values that were clamped or ignored. \
Look at the picture: are the right quantities, labels, forces and orientation there? If anything \
the request needs is missing or wrong, fix it and render again. Do not finish on a figure you have \
not checked.\n\
- {range_rule}\n\
- The note says in one sentence what you made and any compromise. The normal budget is {steps} turns; a tool may once reserve two final recovery turns for capability discovery. Follow the remaining-turn count.\n"
    );
    if has_reference {
        p.push_str(
            "\nThe first message has a reference image. Reproduce it: choose the generator that matches, \
then set parameters so your render has the same shapes, labels, numbers and layout. Compare each \
render with the reference image, not only with the request text.\n",
        );
        p.push_str(if native_tools {
            "The arguments of your first native tool call must carry the optional sees string: a literal description of "
        } else {
            "Your first reply must also carry a \"sees\" field next to the tool call: a literal description of "
        });
        p.push_str(
            "what is drawn (the letters, symbols, labels, numbers and how they are joined) before you choose \
anything. Read the letters. Chemical element symbols joined by lines or double lines, with dots \
beside them, are a molecule's Lewis structure, not forces; arrows labelled F or with a mass are \
forces. Choose the generator from what you read, not from the overall shape.\n\
The reference is the source. Reproduce only what it shows: no title, caption, axis label or text \
that is not visibly in it (words from the request are context, not picture), no answer or solution \
marks, no shaded solution regions, no curves or points the reference does not draw, and a blank \
grid stays blank. Leave a generator's answer/solution/title options off unless the reference shows \
them; give a title or label only when you can read it in the reference.\n",
        );
        p.push_str("\nFor source copying, exact visible givens and topology take priority over a specialized generator. geometry-diagram is a first-class source renderer: it directly represents arbitrary triangles, interior segments, rays and the visible 2D projection of prisms/cylinders/other solids using explicit edges, ellipses, marks, labels and leaders. No 3D camera or solver is required. If a specialized tool lacks a source marker, label, hidden edge, placement or viewpoint, inspect geometry-diagram before settling for a mismatch or claiming no generator. Do not derive missing measures or infer an equation from a supplied curve/field. direction-field has supplied endpoints and observed directions; polar-grid has sampled visible paths. A cropped-off label or missing part of a source is unresolved evidence, not permission to invent it.\n");
        p.push_str("For a graph/grid, include in sees the first/last actual gridline in each direction, the labelled tick cadence, all intervening unlabelled gridlines, the separate vertical/horizontal subdivisions, and which borders/axis arrows are visible. Distinguish the last gridline from white arrow margin and from a data point beyond the grid. Copy those bounds and spacings exactly: do not use padded/nice automatic ranges, round a boundary up, add a box border, or make both minor-grid directions the same unless the source does. coordinate-grid x_minor/y_minor control subdivisions independently. Source copying never substitutes a nearest allowed given or changes a value/scale for a preset; choose an explicit renderer instead.\n");
        p.push_str("For a regular blank Cartesian grid, inspect coordinate-grid first and use it whenever it can preserve the printed givens. Set equations and points to empty strings and keep solutions off. Match the grid bounds and tick spacing, then use x_left_extension, x_right_extension, y_bottom_extension, and y_top_extension to extend the axis shafts without extending the grid. Set the four axis end styles, axis thickness, and number font from the source. Preview and adjust these controls before switching to an explicit drawing; use that fallback if the native grid cannot represent a material source detail.\n");
        p.push_str("For a supplied polar curve without a visibly printed radius formula, use polar-grid curve_points for literal sampled polylines or curve_beziers for visibly smooth source paths over the same native grid. Read its own schema: cubic endpoints and controls are explicit graph-unit positions, not an inferred equation or an automatically fitted curve. Preserve smooth joins, actual contour landmarks, separate connected components and open/closed source endpoints. Never guess a convenient r(theta) equation as a proxy: that can reveal an identification-task answer and alter the shape. In sees record lobe count/directions, positive/negative axis crossings and maximum radial extent; preserve those landmarks, orientation and contour. More points or controls are useful only when supported by actual source ink. A blank polar grid still has no curve.\n");
        p.push_str("Record connectivity as well as labels: identify which strokes/paths are joined and which are separate. A field of disconnected short line elements belongs in direction-field using supplied endpoints or observed directions. Match both segment length and the visible gaps between neighboring strokes; a length equal to lattice spacing can make separate steep strokes appear joined. Never join separate source dashes or paths into one polar curve/polyline, and close a sampled path only when the source visibly closes it.\n");
        p.push_str(PROVIDED_FIELD_BORDERS);
        p.push('\n');
        p.push_str("direction-field field_clip_padding expands only the field-stroke clip margin in SVG pixels; it does not change axes, tick values, sampling bounds or the number of rows. Use it explicitly only when the source shows complete marks beyond the outer sample centers. Widening ymin/ymax changes Column directions sample rows and can add source-absent marks. Never infer a slope formula for a supplied field merely to compress its description; keep observed columns or endpoints.\n");
        p.push_str(GEOMETRY_STROKE_CHECK);
        p.push('\n');
        p.push_str("For source geometry, check the source before choosing coordinates: list each visible endpoint and its direction from its vertex, which vertices are shared, each mark and its actual two legs, each text's edge/sector/point association, and visible versus hidden edge roles. Assign one exact node to every shared vertex. Use geometry-diagram lines through that node for concurrent straight lines and opposite rays; do not approximate concurrence with independently drawn endpoints or a straight line with two slightly different ray directions. Associate angle text with its two source boundary legs even when the source has NO ARC: for example angles:[{\"vertex\":\"O\",\"from\":\"A\",\"to\":\"B\",\"label\":\"b\",\"arcs\":0}]. This binds literal text without drawing an arc or computing a measure. Free labels remain available for source dimension, vertex and annotation text, including intentional source-on-edge text. Count arc/tick marks separately at each named source corner; a label does not imply an arc and a regular-looking polygon does not supply missing marks. Bind every right square to the two legs it actually marks, including projected faces. A numeric dimension label does not imply an outside dimension/height guide, center dot or construction line; draw those only when visible. Compare the tool's rendered incidence/marker inventory with the source; conservative text-box collision warnings do not identify the text's role or prove a source mismatch. Resolve relevant warnings from source evidence, never by snapping a real triangle, moving intentional source text, filling marks or solving numeric angles.\n");
        p.push_str("Trace each structural stroke once from its visible start to its actual end. A faint rear edge passing across a front edge or near a front vertex is not another edge joining that vertex. Keep nonjoining crossings as separate strokes; do not split/snap them or add a connector to complete a familiar solid. Source-observation topology IDs are unverified positional metadata, never printed labels or authority over the pixels. Check their endpoint/join claims against the source; if an essential connection cannot be read, decline with its specific uncertainty rather than fabricate it. Independently inspect each axis endpoint/arrow beyond the last gridline, including whitespace margins; never replace a missing/clipped axis end with a guessed one.\n");
    }
    p.push_str(&format!("\nCatalog (id | title):\n{catalog}"));
    p
}

/// Parses a reply into its first JSON object, tolerating code fences, prose around it, and a second
/// object after it (models sometimes send a tool call and a guess at its result together; only the
/// first is acted on).
fn parse_reply(raw: &str) -> Result<Json, String> {
    let start = raw.find('{').ok_or("the reply had no JSON object")?;
    match serde_json::Deserializer::from_str(&raw[start..]).into_iter::<Json>().next() {
        Some(Ok(v)) if v.is_object() => Ok(v),
        Some(Err(e)) => Err(format!("the reply was not valid JSON ({e})")),
        _ => Err("the reply had no JSON object".to_string()),
    }
}

fn brief(s: &str, n: usize) -> String {
    let one = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= n { one } else { format!("{}...", one.chars().take(n).collect::<String>()) }
}

fn empty_answer_error(error:&str)->bool {
    error.trim().trim_end_matches('.').eq_ignore_ascii_case("The AI returned no answer")
}

pub(crate) fn native_protocol_error(error:&str)->bool {
    matches!(error, "The figure AI must request exactly one tool."
        | "The figure AI requested an unknown tool."
        | "The native tool call has no usable id."
        | "The tool has no name."
        | "Tool arguments must be a JSON string."
        | "The tool arguments were not valid JSON.")
        || error.starts_with("Invalid figure tool arguments: ")
}

pub fn run(request: &str, chat: &mut dyn Chat) -> AgentRun {
    run_with_reference(request, None, chat)
}

/// [`run`] with an optional reference image (PNG/JPEG bytes) the figure should reproduce.
pub fn run_with_reference(request: &str, reference: Option<&[u8]>, chat: &mut dyn Chat) -> AgentRun {
    #[cfg(not(target_arch="wasm32"))]
    { crate::ai::block_on(run_with_reference_async(request,reference,&mut BlockingChat(chat))) }
    #[cfg(target_arch="wasm32")]
    { let _=(request,reference,chat); AgentRun { error:Some("Use the async figure runner in the browser.".into()), ..AgentRun::default() } }
}

pub async fn run_with_reference_async<C: AsyncChat + ?Sized>(request: &str, reference: Option<&[u8]>, chat: &mut C) -> AgentRun {
    run_with_reference_contract_async(request,reference,chat,None,&CheapContext::default()).await
}

async fn run_with_reference_contract_async<C:AsyncChat+?Sized>(request:&str,reference:Option<&[u8]>,chat:&mut C,source_plot:Option<&Json>,cheap:&CheapContext)->AgentRun {
    run_with_reference_budget_async(request,reference,chat,source_plot,AgentBudget::current(),cheap).await
}

/// One attempt within `budget.steps` turns (plus `budget.recovery` reserved recovery turns).
async fn run_with_reference_budget_async<C:AsyncChat+?Sized>(request:&str,reference:Option<&[u8]>,chat:&mut C,source_plot:Option<&Json>,budget:AgentBudget,cheap:&CheapContext)->AgentRun {
    let mut out = AgentRun {tries:1,selected_attempt:1,..AgentRun::default()};
    let native_tools = chat.native_tools();
    let has_reference = reference.is_some();
    let mut inspected = BTreeSet::new();
    let mut first_text = format!("Request: {request}");
    // CHEAPIMPORT_TYPE_IN_CODE: the generators chosen from the source reading arrive already
    // inspected, so the first turn can render. Discovery and declining stay available.
    if !cheap.preload.is_empty() {
        first_text.push_str(&cheap_figure::preload_text(&cheap.preload, has_reference, cheap.field_docs));
        inspected.extend(cheap.preload.iter().map(|id| id.to_string()));
        out.steps.push(StepLog { tool:"preload_figures".into(), summary:cheap.preload.join(", ") });
    }
    // CHEAPIMPORT_PREFILL: starting values for the offered generators, and the source reading's
    // family generators with theirs. Text only: nothing is applied unless the agent sends it.
    if let Some(p) = &cheap.prefill {
        let (text, family) = prefill::first_turn_text(&cheap.preload, has_reference, p);
        if !text.is_empty() {
            first_text.push_str(&text);
            out.steps.push(StepLog { tool:"prefill_offer".into(), summary:if family.is_empty() { "starting values".into() } else { format!("starting values; family {}", family.join(", ")) } });
        }
    }
    let mut first = Turn::new("user", first_text);
    if let Some(img) = reference {
        first.images.push(img.to_vec());
    }
    let mut turns = vec![Turn::new("system", system_prompt_steps(has_reference, native_tools, budget.steps)), first];
    let mut bad = 0;
    let mut asked_note = false;
    // A hand-drawn coordinate graph is sent back once with the suggestion to use coordinate-grid.
    let mut grid_suggested = false;
    let mut label_repair_sent = false;
    let mut last: Option<Rendered> = None;
    let mut shown = Vec::new();
    let mut offered_geometry = false;
    let mut limit = budget.steps;
    let mut retried_empty_answer = false;
    let mut protocol_repairs = 0;
    let mut traced_messages=0;

    for step in 0..budget.cap() {
        if step >= limit { break; }
        let response=match chat.chat(&turns).await {
            Ok(raw) if raw.trim().is_empty()=>Err("The AI returned no answer.".to_string()),
            other=>other,
        };
        let mut trace=TurnTrace::capture(step+1,limit,&turns[traced_messages..],&response);
        trace.provider_reply=chat.take_provider_reply();
        out.turns.push(trace);
        traced_messages=turns.len();
        let raw = match response {
            Ok(r) => r,
            Err(e) if empty_answer_error(&e) && !retried_empty_answer && step+1<limit => {
                retried_empty_answer=true;
                out.steps.push(StepLog {tool:"retry_empty_answer".into(),summary:"retrying one empty model response with unchanged context within the turn budget".into()});
                // No synthetic assistant reply or error prompt: the identical provider/model
                // receives the identical context. The failed call still consumes this turn.
                continue;
            }
            Err(e) if native_tools && native_protocol_error(&e)
                && protocol_repairs < MAX_BAD_REPLIES && step+1 < limit => {
                protocol_repairs += 1;
                out.steps.push(StepLog {tool:"retry_native_tool_reply".into(),summary:format!("requesting a valid native tool call after protocol error {protocol_repairs}/{MAX_BAD_REPLIES}, within the existing turn budget")});
                turns.push(Turn::new("user",format!("Your last response was not a valid native function tool call: {e} No command from that response was executed. Continue using exactly ONE native function call and its schema. To finish, call finish_figure; if you cannot satisfy the source, call cannot_make_figure with the specific reason. Do not write prose or a JSON command in content. Existing source checks and turn limits still apply.")));
                continue;
            }
            Err(e) => {
                out.error = Some(format!("the model call failed: {e}"));
                return out;
            }
        };
        if crate::env_var("VERSHION_AGENT_DEBUG").as_deref() == Ok("1") {
            eprintln!("[agent reply {}] {}", step + 1, brief(&raw, 600));
        }
        turns.push(Turn::new("assistant", raw.clone()));

        let mut cmd = match parse_reply(&raw) {
            Ok(c) => {
                if out.sees.is_none() {
                    out.sees = c.get("sees").and_then(Json::as_str).map(str::to_string);
                }
                c
            }
            Err(e) => {
                bad += 1;
                if bad > MAX_BAD_REPLIES {
                    out.error = Some(format!("the model kept sending invalid replies ({e})"));
                    return out;
                }
                out.steps.push(StepLog { tool: "invalid".into(), summary: e.clone() });
                turns.push(Turn::new("user", format!("Error: {e}. Reply with exactly one JSON object as described.")));
                continue;
            }
        };

        if cheap.strict_tools { strict_numbers_as_text(&mut cmd, has_reference); }

        if let Some(why) = cmd.get("cannot") {
            let why = why.as_str().map(str::to_string).unwrap_or_else(|| why.to_string());
            if reference.is_some() && !inspected.contains("geometry-diagram") && !offered_geometry {
                offered_geometry = true;
                inspected.insert("geometry-diagram".to_string());
                limit = limit.max(step + 1 + budget.recovery).min(budget.cap());
                out.steps.push(StepLog {tool:"discover_fallback".into(),summary:"inspected geometry-diagram before declining source recreation".into()});
                let schema = tool_get_cheap(&json!({"id":"geometry-diagram"}), has_reference, cheap).unwrap_or_default();
                if cheap.catalog_only {
                    turns.push(Turn::new("user",format!("Before declining: this explicit geometry renderer may be used ONLY if the source is a real geometry figure (plane shapes, angles, triangles, polygons, circles, constructions, solids or a number line). If the source is anything else (a graph, chart, table, apparatus, instrument, circuit, force or ray diagram, biology or chemistry drawing), do not use it: decline, and the teacher keeps the original picture. For a geometry figure, render it with these primitives, inspect the result, then finish; this recovery is offered only once.\n{schema}\n({} turns left)",limit-step-1)));
                    continue;
                }
                turns.push(Turn::new("user",format!("Before declining, inspect this available explicit source renderer. The limitation of one specialized generator is not the capability of the catalog. It can copy the visible 2D projection with editable primitives; preserve only readable givens and do not invent content missing from a crop. If these primitives cover the source, render it and inspect the result, then finish. If they truly cannot represent it, explain why and decline. This recovery is offered only once.\n{schema}\n({} turns left)",limit-step-1)));
                continue;
            }
            out.steps.push(StepLog { tool: "cannot".into(), summary: brief(&why, 120) });
            out.declined = Some(why);
            return out;
        }

        // Deliver this id's actual schema before any rendering, including a direct final.
        // A get for another id is not authorization to invent this generator's parameters.
        // Do not run the submitted drawing yet: the next model turn can apply the schema.
        let drawing = cmd.get("final").or_else(|| {
            (cmd.get("tool").and_then(Json::as_str) == Some("render_figure"))
                .then(|| cmd.get("args")).flatten()
        });
        if let Some(id) = drawing.and_then(|a| a.get("id")).and_then(Json::as_str) {
            if !inspected.contains(id) {
                if let Ok(schema) = tool_get_cheap(&json!({"id":id}), has_reference, cheap) {
                    inspected.insert(id.to_string());
                    limit = limit.max(step + 1 + budget.recovery).min(budget.cap());
                    out.steps.push(StepLog { tool:"get_figure".into(), summary:format!("{id} (required schema before drawing; submitted figure not rendered)") });
                    turns.push(Turn::new("user",format!("Before this generator's first render, inspect its own get_figure schema below. The submitted drawing has NOT been rendered. Use this schema to render and inspect the PNG, then finish. Fetching another generator does not describe this one.\n{schema}\n({} turns left)",limit-step-1)));
                    continue;
                }
            }
        }

        // CHEAPIMPORT_GEO_FRIENDLY: a geometry-diagram the strict parser refuses is rewritten into
        // its canonical form before anything else sees it, or every problem is reported at once.
        if cheap.geo_friendly {
            if let Some(reply) = geo_friendly_command(&mut cmd, has_reference) {
                // A final that cannot be drawn counts as a bad reply, as it does without the flag.
                if cmd.get("final").is_some() {
                    bad += 1;
                    if bad > MAX_BAD_REPLIES {
                        out.error = Some(format!("the final figure was invalid ({})", brief(&reply, 300)));
                        return out;
                    }
                }
                out.steps.push(StepLog { tool: "geo_check".into(), summary: brief(&reply, 120) });
                turns.push(Turn::new("user", format!("{reply}\n({} turns left)", limit - step - 1)));
                continue;
            }
        }
        let drawing = cmd.get("final").or_else(|| {
            (cmd.get("tool").and_then(Json::as_str) == Some("render_figure"))
                .then(|| cmd.get("args")).flatten()
        });

        // CHEAPIMPORT_STRICT_TOOLS: refuse a drawing with values the generator would clamp,
        // ignore or replace, or one the reviewer already rejected, before anything is rendered.
        if cheap.strict_tools {
            if let Some(refusal) = drawing.and_then(|a| strict_refusal(a, has_reference, &cheap.rejected)) {
                out.steps.push(StepLog { tool: "strict_check".into(), summary: brief(&refusal, 120) });
                turns.push(Turn::new("user", format!("{refusal}\n({} turns left)", limit - step - 1)));
                continue;
            }
        }

        if let Some(fin) = cmd.get("final") {
            let id = fin.get("id").and_then(Json::as_str).unwrap_or("");
            // The note belongs inside `final`, but models often put it beside it; take either.
            let note = fin.get("note").or_else(|| cmd.get("note")).and_then(Json::as_str).unwrap_or("").to_string();
            // A silent compromise (a value the generator could not take) is the failure to prevent:
            // ask once for the note, which must name anything asked for that was not delivered.
            if note.trim().is_empty() && !asked_note {
                asked_note = true;
                out.steps.push(StepLog { tool: "final".into(), summary: "asked for a note".into() });
                turns.push(Turn::new(
                    "user",
                    "Your final reply has an empty note. Send the same final again with a one-sentence note saying what you made. \
If anything the request asked for is not in the figure (a value beyond the generator's range, a missing element), name what was asked and what you used.",
                ));
                continue;
            }
            match render_context(id, fin.get("params").unwrap_or(&Json::Null), has_reference) {
                Ok(r) => {
                    // CHEAPIMPORT_CLIP_CHECK: a canvas refit happens before anything else sees
                    // the render, so the preview, the checks and the saved spec all describe it.
                    let r = if cheap.clip_check { clip_check::check(id, fin.get("params").unwrap_or(&Json::Null), has_reference, r) } else { r };
                    if !shown.contains(&r.spec) {
                        // A final delta is a new drawing. Show the actual canonical render and
                        // metadata before allowing confirmation, within the shared global cap.
                        shown.push(r.spec.clone());
                        limit = limit.max(step + 1 + budget.recovery).min(budget.cap());
                        out.steps.push(StepLog {tool:"render_figure".into(),summary:format!("{id} (automatic final preview); spec={}",serde_json::to_string(&r.spec).unwrap_or_default())});
                        let mut t = Turn::new("user", format!("Your final parameters had not been rendered and shown in this attempt. Inspect this actual PNG and its metadata. Confirm the same parameters with final, or correct and render them; changing final parameters requires another preview.\n{}{}{}\n({} turns left)",render_feedback_relaxed(id,&r,source_plot,cheap.catalog_only),render_echo_text(&r,cheap),clip_check::reply_text(&r),limit-step-1));
                        t.images.push(r.png.clone());
                        turns.push(t);
                        // An automatic preview is not a confirmed final. In particular, a
                        // preview queued on the last turn has not reached another model call.
                        // Keep the prior explicit render as the turn-limit fallback instead.
                        continue;
                    }
                    // CHEAPIMPORT_CLIP_CHECK: a final that still cuts ink off at the canvas edge
                    // is never accepted. It gets a repair turn while one remains (the recovery
                    // reserve may supply it); with none left the attempt fails and the crop is kept.
                    if let Some(report)=&r.clip {
                        limit = limit.max(step + 1 + budget.recovery).min(budget.cap());
                        out.steps.push(StepLog{tool:"clip_check".into(),summary:format!("{id}: {}",brief(&figures::clip::describe(report),120))});
                        if step+1<limit {
                            turns.push(Turn::new("user",clip_check::repair_text(report,limit-step-1)));
                            continue;
                        }
                        out.error=Some(clip_check::failure_text(report));
                        return out;
                    }
                    if let Some(check)=source_plot_check(id,&r,source_plot,cheap.catalog_only) {
                        out.source_plot_check=Some(check.clone());
                        if let Some(reason)=source_plot_conflict(&check) {
                            out.steps.push(StepLog{tool:"final".into(),summary:format!("rejected: {reason}")});
                            turns.push(Turn::new("user",format!("{reason} Compare the unchanged source pixels and correct only a real mismatch. The source-only reading is unverified; if it is wrong or genuinely uncertain, decline with the specific reason rather than force a misleading figure. Existing turn limits still apply.\n{check}")));
                            continue;
                        }
                    }
                    if id == "geometry-diagram" && let Some(why) = reference.and_then(|src| dash_check::diagnosis(&r.spec.params, src)) {
                        out.steps.push(StepLog { tool: "dash_check".into(), summary: why });
                    }
                    let (r, mut dash_notes) = with_measured_dashes(r, reference, has_reference);
                    let (r, minus_notes) = with_clear_minus_signs(r, has_reference);
                    dash_notes.extend(minus_notes);
                    let (r, case_notes) = with_vertex_label_case(r, has_reference);
                    dash_notes.extend(case_notes);
                    if !dash_notes.is_empty() {
                        out.steps.push(StepLog { tool: "final".into(), summary: brief(&dash_notes.join(" "), 160) });
                    }
                    // Measured defects bind: such a final cannot stand, at any turn.
                    let blocking = binding_conflicts(&r, reference);
                    if !blocking.is_empty() {
                        out.steps.push(StepLog { tool: "final".into(), summary: format!("rejected: {}", brief(&blocking.join(" "), 160)) });
                        turns.push(Turn::new("user", format!("{} This final cannot be accepted while these measured defects remain. Correct them and render again, or decline with cannot_make_figure and the specific reason. Existing turn limits still apply.", blocking.join(" "))));
                        continue;
                    }
                    if id == "geometry-diagram" && !grid_suggested && let Some(hint) = dash_check::hand_drawn_grid(&r.spec.params) {
                        grid_suggested = true;
                        out.steps.push(StepLog { tool: "final".into(), summary: "returned once: hand-drawn coordinate graph".into() });
                        turns.push(Turn::new("user", format!("{hint} Existing turn limits still apply.")));
                        continue;
                    }
                    // CHEAPIMPORT_LABEL_CHECK: a final whose own text lacks printed labels the
                    // source reading recorded gets one repair turn naming them, before any review.
                    // Sending the same final again accepts it; the judge is told what is missing.
                    if let Some(required)=cheap.labels.as_ref().filter(|_|!label_repair_sent&&step+1<limit) {
                        let missing=cheap_figure::missing_labels(required,&spec_texts(&r.spec));
                        if !missing.is_empty() {
                            label_repair_sent=true;
                            out.steps.push(StepLog{tool:"label_check".into(),summary:format!("{id}: missing {}",brief(&missing.join(", "),120))});
                            turns.push(Turn::new("user",cheap_figure::label_feedback(&missing,limit-step-1)));
                            continue;
                        }
                    }
                    // Clamped or ignored values are always flagged, whether or not the model said so.
                    let note = if r.notes.is_empty() {
                        note
                    } else if note.is_empty() {
                        format!("Adjusted: {}.", r.notes.join("; "))
                    } else {
                        format!("{note} Adjusted: {}.", r.notes.join("; "))
                    };
                    let note = if dash_notes.is_empty() { note } else { format!("{note} {}", dash_notes.join(" ")) };
                    let note=format!("{note}{}",geometry_warnings(&r));
                    let note=if r.refit.is_some() {format!("{note} The canvas was enlarged in code so no ink is cut off.")} else {note};
                    out.steps.push(StepLog { tool: "final".into(), summary: format!("{id}: {}", brief(&note, 120)) });
                    out.note = note;
                    out.spec = Some(r.spec);
                    out.png = Some(r.png);
                    return out;
                }
                Err(e) => {
                    bad += 1;
                    if bad > MAX_BAD_REPLIES {
                        out.error = Some(format!("the final figure was invalid ({e})"));
                        return out;
                    }
                    out.steps.push(StepLog { tool: "final".into(), summary: format!("rejected: {e}") });
                    turns.push(Turn::new("user", format!("Error: {e}. Fix the final figure or keep working.")));
                    continue;
                }
            }
        }

        let tool = cmd.get("tool").and_then(Json::as_str).unwrap_or("");
        let args = cmd.get("args").cloned().unwrap_or_else(|| json!({}));
        let remaining = limit - step - 1;
        let (text, image, summary) = match tool {
            "list_figures" => {
                let t = tool_list(&args);
                let n = t.lines().count();
                (t, None, format!("{n} figures"))
            }
            "get_figure" => match tool_get_cheap(&args, has_reference, cheap) {
                Ok(t) => {
                    let id = args.get("id").and_then(Json::as_str).unwrap_or("");
                    inspected.insert(id.to_string());
                    (t, None, id.to_string())
                }
                Err(e) => (format!("Error: {e}"), None, format!("error: {e}")),
            },
            "render_figure" => match render_args_context(&args, has_reference) {
                Ok(r) => {
                    let id = args.get("id").and_then(Json::as_str).unwrap_or("");
                    let r = if cheap.clip_check { clip_check::check(id, args.get("params").unwrap_or(&Json::Null), has_reference, r) } else { r };
                    let t = format!("{}{}{}", render_feedback_relaxed(id, &r,source_plot,cheap.catalog_only), render_echo_text(&r, cheap), clip_check::reply_text(&r));
                    let summary = if r.notes.is_empty() { id.to_string() } else { format!("{id} ({} adjusted)", r.notes.len()) };
                    let summary = if r.clip.is_some() { format!("{summary} (ink cut at the canvas edge)") } else if r.refit.is_some() { format!("{summary} (canvas refit)") } else { summary };
                    let png = r.png.clone();
                    shown.push(r.spec.clone());
                    last = Some(r);
                    (t, Some(png), summary)
                }
                Err(e) => (format!("Error: {e}"), None, format!("error: {e}")),
            },
            other => {
                bad += 1;
                if bad > MAX_BAD_REPLIES {
                    out.error = Some(format!("the model kept calling unknown tools ({other:?})"));
                    return out;
                }
                let msg = if other.is_empty() {
                    "Error: your reply had no \"tool\", \"final\" or \"cannot\" key. Send exactly one JSON object, e.g. {\"tool\": \"get_figure\", \"args\": {\"id\": \"...\"}}.".to_string()
                } else {
                    format!("Error: unknown tool {other:?}. Tools: list_figures, get_figure, render_figure, or reply with final.")
                };
                (msg, None, format!("unknown tool {other:?}"))
            }
        };
        out.steps.push(StepLog { tool: tool.to_string(), summary });
        let mut t = Turn::new("user", format!("{text}\n({remaining} turns left)"));
        if let Some(png) = image {
            t.images.push(png);
        }
        turns.push(t);
    }

    // Out of turns: keep the last figure the model rendered, so the work is not thrown away.
    match last {
        // CHEAPIMPORT_CLIP_CHECK: a last render that cuts ink off is not kept for the judge.
        Some(r) if r.clip.is_some() => {
            out.steps.push(StepLog{tool:"clip_check".into(),summary:"turn limit: the last render cuts ink at the canvas edge".into()});
            out.error=Some(format!("Stopped at the turn limit, and {}",clip_check::failure_text(r.clip.as_ref().unwrap())));
        }
        Some(r) => {
            let (r, mut dash_notes) = with_measured_dashes(r, reference, has_reference);
            let (r, minus_notes) = with_clear_minus_signs(r, has_reference);
            dash_notes.extend(minus_notes);
            let (r, case_notes) = with_vertex_label_case(r, has_reference);
            dash_notes.extend(case_notes);
            if let Some(check)=source_plot_check(&r.spec.id,&r,source_plot,cheap.catalog_only) {
                out.error=source_plot_conflict(&check);
                out.source_plot_check=Some(check);
            }
            let blocking = binding_conflicts(&r, reference);
            if !blocking.is_empty() && out.error.is_none() {
                out.error = Some(blocking.join(" "));
            }
            out.note = format!("Stopped at the turn limit; this is the last figure rendered.{}{}",dash_notes.iter().map(|n|format!(" {n}")).collect::<String>(),geometry_warnings(&r));
            out.spec = Some(r.spec);
            out.png = Some(r.png);
        }
        None => out.error = Some("the model used all its turns without confirming a final or explicitly rendering a figure".to_string()),
    }
    out
}

// ---------- reviewing a figure against its reference ----------

/// A vision model's read of one finished figure.
#[derive(Clone, Debug, Serialize)]
pub struct Verdict {
    pub matches: bool,
    pub problems: Vec<String>,
}

/// Looks at a finished figure (and the reference, if there was one) and says whether it fits the request.
pub trait Judge {
    fn judge(&mut self, request: &str, figure: &[u8], reference: Option<&[u8]>) -> Result<Verdict, String>;
    fn take_turn_trace(&mut self) -> Option<TurnTrace> { None }
}

/// The configured provider as judge. Pass a different model in `cfg` for a second opinion.
pub struct ModelJudge<'a> {
    pub cfg: &'a AiCfg,
    turn_trace: Option<TurnTrace>,
}

pub trait AsyncJudge {
    fn judge(&mut self, request: &str, figure: &[u8], reference: Option<&[u8]>) -> impl std::future::Future<Output=Result<Verdict,String>>;
    fn take_turn_trace(&mut self) -> Option<TurnTrace> { None }
}
impl AsyncJudge for ModelJudge<'_> {
    async fn judge(&mut self, request: &str, figure: &[u8], reference: Option<&[u8]>) -> Result<Verdict,String> { self.judge_async(request,figure,reference).await }
    fn take_turn_trace(&mut self) -> Option<TurnTrace> { self.turn_trace.take() }
}
impl Judge for ModelJudge<'_> {
    fn take_turn_trace(&mut self) -> Option<TurnTrace> { self.turn_trace.take() }
    fn judge(&mut self, request: &str, figure: &[u8], reference: Option<&[u8]>) -> Result<Verdict,String> {
        #[cfg(not(target_arch="wasm32"))]
        { crate::ai::block_on(self.judge_async(request,figure,reference)) }
        #[cfg(target_arch="wasm32")]
        { let _=(request,figure,reference); Err("Use the async figure judge in the browser.".into()) }
    }
}
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
struct BlockingJudge<'a>(&'a mut dyn Judge);
impl AsyncJudge for BlockingJudge<'_> {
    async fn judge(&mut self, request: &str, figure: &[u8], reference: Option<&[u8]>) -> Result<Verdict,String> { self.0.judge(request,figure,reference) }
    fn take_turn_trace(&mut self) -> Option<TurnTrace> { self.0.take_turn_trace() }
}

impl<'a> ModelJudge<'a> {
    pub fn new(cfg: &'a AiCfg) -> Self { Self { cfg, turn_trace:None } }
    pub async fn judge_async(&mut self, request: &str, figure: &[u8], reference: Option<&[u8]>) -> Result<Verdict, String> {
        self.turn_trace=None;
        let (mut details, mut detail_error) = match reference {
            Some(r) => match (judge_detail::make(figure,1,3),judge_detail::make(r,2,4)) {
                (Ok(a),Ok(b)) => (vec![a,b],None),
                (a,b) => (Vec::new(),Some([a.err().map(|e|format!("Candidate detail: {e}")),b.err().map(|e|format!("Reference detail: {e}"))].into_iter().flatten().collect::<Vec<_>>().join("; "))),
            },
            None => (Vec::new(),None),
        };
        if let Some(r)=reference && details.len()==2
            && !judge_details_fit_budget([figure.len(),r.len(),details[0].png.len(),details[1].png.len()])
        {
            details.clear();
            detail_error=Some("Pixel detail panels exceeded the shared relay attachment budget; the two original images were retained without extra panels.".into());
        }
        let mut images: Vec<&[u8]> = vec![figure];
        let mut prompt = format!(
            r#"You check a figure made for an exam question. Request: {request:?}
Image 1 is the figure that was made."#
        );
        if let Some(r) = reference {
            images.push(r);
            prompt.push_str(" Image 2 is the reference picture it was supposed to reproduce; compare the two shapes, labels, numbers and layout.");
            if details.len()==2 {
                images.extend(details.iter().map(|panel|panel.png.as_slice()));
                prompt.push_str(" Image 3 is a pixel-only detail panel of image 1; image 4 is the matching detail panel of image 2. In EACH detail panel, the TOP tile is the full-height LEFT 30% strip and the BOTTOM tile is the full-width BOTTOM 30% strip. Tiles repeat original pixels with integer nearest-neighbour enlargement, without new strokes, labels, interpolation or guessed facts. White gutters and unused canvas are only panel layout, not source blank regions or missing grid. Use these views to read small signs, labels and border contacts; still compare the complete original images 1 and 2 for the whole figure. The panels contain no observer interpretation or expected-answer text.");
            }
            prompt.push_str(" For grids, compare the first/last gridlines separately from arrow margins and data extrema, every labelled tick and intervening unlabelled line in each direction, and which borders are actually present. Extra padded range, a rounded-up grid edge, missing subdivision or extra box border is a mismatch even if point positions or labels look close. For geometry, compare vertex names, joined endpoints, exact per-vertex congruence-mark counts, right squares/colors, visible/hidden edges and projection. Do not infer an equation, solved measure or missing part of a cropped source. Unreadable source evidence cannot justify matches=true.");
            prompt.push_str(" For polar curves compare lobe count and direction, axis/radial intercepts, maximum radius and the contour against the numbered circles/spokes; matching a broad family of curve is insufficient. A rotated, rescaled or guessed-formula substitute is a mismatch. Do not infer an equation from either image.");
            prompt.push_str(" Compare connectivity and visible gaps: disconnected short field segments must remain visibly separate, not become touching/continuous columns or a joined polyline. Extra joins or a falsely closed source path are mismatches even if sample positions are otherwise close.");
            prompt.push(' ');
            prompt.push_str(PROVIDED_FIELD_BORDERS);
            prompt.push(' ');
            prompt.push_str(GEOMETRY_STROKE_CHECK);
            prompt.push_str(" Concurrent lines must share one vertex rather than forming a small triangle; opposite rays of a source straight line must not kink. Angle labels must lie in and name the same source sector, not cross a boundary ray. Count source arcs/ticks at every individual corner, and identify both legs of each right-square mark; neither text nor apparent regularity supplies a mark. Rendered structural metadata describes image1 only and must not be treated as expected source givens.");
            prompt.push_str(" Independently trace each faint/hidden source stroke from its actual start to end. Compare nonjoining crossings separately from shared vertices: an added connector to a nearby front vertex, a split/kink in a straight rear edge or an extra branch is a mismatch. Do not complete a familiar solid from expectation. Check each positive/negative axis arrow or line end beyond the last gridline and its margin; an intact grid does not excuse a missing endpoint. If the source cannot resolve an essential join or endpoint, report the uncertainty and reject instead of guessing.");
        }
        prompt.push_str(
            r#" Judge only what you can see. Does the figure show everything the request asks for, with the right quantities, labels and orientation, and nothing misleading? When a reference is given, anything visible in image 1 but absent from image 2 is a mismatch: an added title or caption, extra text, answer or solution marks, shading, a plotted curve or point. Every printed label, number, scale and arrow in image 2 must be present in image 1. Reply with one JSON object: {"matches": true or false, "problems": ["short problem", ...]}. Use an empty list when it matches."#,
        );
        if reference.is_some() {
            prompt.push_str(" Unless the request states that arrowhead style is selectable for this figure, arrowhead STYLE is not a changed given: open (chevron or barbed) versus filled (solid triangle) heads, and their size, are cosmetic, while a missing, extra or reversed arrowhead remains a mismatch. For line-and-angle diagrams, endpoints, slopes and label offsets need not be pixel-exact: the redraw keeps the source when every line and ray, every vertex, join and crossing, each label inside the same angle sector it names in the source, and every supplied measure are present and uncontradicted. Small shifts that change none of these (a few percent of the figure size) are cosmetic and alone do not justify matches=false. A label moved into a different sector, a changed crossing or join, an added kink or curvature, or an angle that visibly contradicts its printed measure remain mismatches.");
            // Owner ruling 2026-11-24, confirmed for the app's judge 2026-11-27: an added end scale label passes.
            prompt.push_str(" One narrow exception to added text: a tick label that image 1 adds at a value the source scale already fixes (a closing \"10\" after printed 2, 4, 6, 8 at the same spacing, or a \"0\" at the origin) is cosmetic when every printed tick, label and gridline is kept and no reading changes. Any other added number, a label at a value the source scale does not reach, or a changed scale remains a mismatch.");
            prompt.push_str(" Apply the established source-fidelity criterion, not pixel-identical typography: minor font, stroke-weight or arrowhead styling, and small changes to the unlabelled tail of an arrowed axis, alone are not changed givens. Do not claim a changed numeric range merely from an unlabelled axis tail when every source gridline and tick value is retained. Missing arrows, extra/missing gridlines, changed ranges, labels, units, supplied-curve endpoints, given marks, connectivity or meaningful contacts remain mismatches. Read signs literally from the images, including small minus strokes; nearby grid stubs and white text backing can be misleading. Do not infer a sign from axis position or conventional expectations. If essential evidence remains unreadable, report that uncertainty and reject; never invent a confident difference. COSMETIC, never a reason for matches=false on its own: rendering style (a clean flat line drawing of a pictorial, shaded or 3D source is the expected editable form), colours and background, shading, the fill pattern, hatching, texture or tonal density of a solid area, the drawn detail of a pictured object or organism whose identity is carried by its printed name or by the question (a simple outline in the same place, with the same name, arrows and connections, keeps it), the body style of block or gradient arrows (their direction, ends and connections still count), decorative hardware, and extra surrounding context that the crop does not show but that changes neither what the figure means nor any value that can be read from it (for example a stand, post, base, frame, housing or pointer assembly around an instrument, or the rest of an apparatus beyond the crop). This exception applies only to such surrounding context; an added title, caption, text, value, answer, solution mark, curve or point is never cosmetic. MUST STILL MATCH: every scale with its graduations, subdivisions and units, the position of each pointer, rider, needle, meniscus or liquid level, every value and label (including numbers or words printed beside the drawing's rows or parts, a line of text printed inside it, numbered answer lines at the ends of its leaders, and every blank answer line printed inside the drawing), every operator sign as printed (÷ is not +), and anything a question depends on. A rider or level in a different place, or missing subdivision ticks, remains a mismatch. A flat or vertical stretch of a plotted line that runs along a gridline is still part of the line and must be drawn as the line, not left to the gridline; a missing stretch is a mismatch. List concrete material differences, not cosmetic differences alone, in problems. Settle each possible difference against Image 2 before you write it: leave out anything Image 2 shows to be the same (text printed in Image 2 is part of the source, never an addition), never list a retraction or correction as a problem, and when no material difference remains answer matches=true.");
        }
        if reference.is_some() && self.cfg.catalog_only {
            prompt.push_str(JUDGE_STYLE_WAIVED);
        }
        let mut turn=Turn::new("user",prompt);
        turn.images=images.iter().map(|image|image.to_vec()).collect();
        let mut provider_reply=None;
        let response=crate::ai::chat_turns_traced_async(&self.cfg.with_output(vershion_ai_core::judge()).with_step("judge"),std::slice::from_ref(&turn),0.0,&mut provider_reply).await;
        let mut trace=TurnTrace::capture(1,1,std::slice::from_ref(&turn),&response);
        trace.image_derivations=details.iter().map(|p|p.derivation.clone()).collect();
        trace.image_detail_error=detail_error;
        trace.provider_reply=provider_reply;
        self.turn_trace=Some(trace);
        let result=Self::parse_verdict(response?);
        if let Err(error)=&result {self.turn_trace.as_mut().unwrap().error=Some(error.clone());}
        result
    }

    fn parse_verdict(raw: String) -> Result<Verdict,String> {
        Self::parse_verdict_with(raw,crate::ai::cheap::cheap_flag(crate::ai::cheap::TOLERANT_JSON))
    }

    /// [`Self::parse_verdict`] with the `CHEAPIMPORT_TOLERANT_JSON` flag passed in. Off, the
    /// verdict is the object starting at the first `{`, as always. On, a reply that fails that
    /// way is read again with [`crate::ai::cheap::tolerant_object`] (code fence stripped, then
    /// the first balanced object that parses), and a reply that still fails is printed as a
    /// one-line marker.
    fn parse_verdict_with(raw: String, tolerant: bool) -> Result<Verdict,String> {
        let strict=Self::verdict_object(&raw).and_then(|v|Self::verdict(&v));
        if !tolerant {return strict;}
        strict.or_else(|error|{
            crate::ai::cheap::tolerant_object(&raw).ok_or(error).and_then(|v|Self::verdict(&v))
        }).inspect_err(|error|crate::ai::cheap::report_parse_failure("judge",error,&raw))
    }
    fn verdict_object(raw: &str) -> Result<Json,String> {
        let start = raw.find('{').ok_or("the judge sent no JSON")?;
        serde_json::Deserializer::from_str(&raw[start..]).into_iter::<Json>().next().ok_or("the judge sent no JSON")?.map_err(|e| e.to_string())
    }
    fn verdict(v: &Json) -> Result<Verdict,String> {
        Ok(Verdict {
            matches: v.get("matches").and_then(Json::as_bool).ok_or("the judge's reply has no matches field")?,
            problems: v.get("problems").and_then(Json::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default(),
        })
    }
}

/// Leave room for base64, the prompt and JSON within the shared relay body limit.
/// Oversized optional details must never turn an otherwise valid full-pair request into an error.
fn judge_details_fit_budget(lengths: [usize;4]) -> bool {
    lengths[2..].iter().all(|n|*n<=4*1024*1024)
        && lengths.into_iter().try_fold(0usize,usize::checked_add).is_some_and(|sum|sum<=8*1024*1024)
}

// ---------- trying again ----------

/// Attempts made at an image-to-figure request before settling.
pub const MAX_TRIES: usize = 3;

/// The same request again, told what the earlier attempts drew and what went wrong with them.
fn retry_request(request: &str, earlier: &[String]) -> String {
    let mut s = request.to_string();
    s.push_str("\n\nEarlier attempts did not work:");
    for (i, e) in earlier.iter().enumerate() {
        s.push_str(&format!("\n- Attempt {}: {e}", i + 1));
    }
    s.push_str("\nLook at the reference picture again, slowly, and change what was wrong rather than repeating it. Read counts and labels from the picture itself.");
    s.push_str(" If a specialized geometry generator could not preserve a source label, marker, hidden edge, placement or projected solid shape, inspect geometry-diagram and copy the visible 2D drawing with explicit primitives. Do not repeat a known mismatch or derive missing givens.");
    s
}

fn describe(spec: &FigureSpec) -> String {
    format!("{} {}", spec.id, serde_json::to_string(&spec.params).unwrap_or_default())
}

/// Figures whose generator can draw either a filled or an open arrowhead must match the source's.
const SELECTABLE_ARROWHEADS: &str = "ARROWHEAD STYLE IS SELECTABLE for this figure (Triangle arrow = filled head, Line arrow = unfilled two-stroke V, plus Circle and None). A head with a dark filled interior is a Triangle arrow even when its back edge is swept back, notched or barbed; only a head made of two separate strokes with white between them is a Line arrow. Treat a missing or extra end, or a CLEAR filled-versus-unfilled difference, as a mismatch, naming the end. If the fill cannot be read at this resolution, do not reject for arrowhead style.";
fn selectable_arrowheads(id:&str)->bool{
    find(id).is_some_and(|d|(d.params)().iter().any(|p|matches!(&p.kind,crate::figures::Kind::Choice(options) if options.contains(&"Triangle arrow")&&options.contains(&"Line arrow"))))
}
fn judge_request(request:&str,spec:&FigureSpec)->String{
    let request=if selectable_arrowheads(&spec.id){format!("{request}\n{SELECTABLE_ARROWHEADS}")}else{request.to_string()};
    let request=request.as_str();
    if spec.id!="geometry-diagram"{return request.into();}
    let Some(d)=find(&spec.id)else{return request.into()};let p=crate::figures::spec::params_from_spec(d,spec);
    match figures::geometry_diagram::semantic_report(&p){Ok(g)=>format!("{request}\nRendered structure for IMAGE 1 ONLY, not the source or expected givens: {}. Compare these named incidences, marker leg pairs/counts and any conditional warnings with the source image. Do not accept them as source facts or automatically repair a genuine source triangle.",serde_json::to_string(&g).unwrap_or_default()),Err(_)=>request.into()}
}

/// [`run_with_reference`] with up to `tries` attempts. An attempt is tried again when it ends in an
/// error, or when `judge` says the figure does not match the reference; the next attempt is told what
/// the earlier ones drew and what the reviewer saw. It stops early when the model declines (that is an
/// answer), when the reviewer cannot be reached, or when an attempt redraws a figure already tried (the
/// model is standing by it). The result is the last attempt that made a figure, else the last attempt.
pub fn run_with_retries(request: &str, reference: Option<&[u8]>, chat: &mut dyn Chat, judge: Option<&mut dyn Judge>, tries: usize) -> AgentRun {
    #[cfg(not(target_arch="wasm32"))]
    {
        let mut judge=judge.map(BlockingJudge);
        crate::ai::block_on(run_with_retries_async(request,reference,&mut BlockingChat(chat),judge.as_mut(),tries))
    }
    #[cfg(target_arch="wasm32")]
    { let _=(request,reference,chat,judge,tries); AgentRun {error:Some("Use the async figure runner in the browser.".into()),..AgentRun::default()} }
}

pub async fn run_with_retries_async<C: AsyncChat+?Sized,J:AsyncJudge+?Sized>(
    request: &str, reference: Option<&[u8]>, chat: &mut C, judge: Option<&mut J>, tries:usize,
) -> AgentRun {
    run_with_retries_context_async(request,reference,chat,judge,tries,None,None,&CheapContext::default()).await
}

/// [`judge_request`] plus, with `CHEAPIMPORT_LABEL_CHECK`, the caption rule and the code text
/// check of this figure ([`cheap_figure::judge_note`]). Without the flag it is unchanged.
fn judge_request_cheap(request:&str,spec:&FigureSpec,cheap:&CheapContext)->String{
    let mut ask=judge_request(request,spec);
    if let Some(required)=&cheap.labels {
        ask.push_str(&cheap_figure::judge_note(required,&cheap_figure::missing_labels(required,&spec_texts(spec))));
    }
    ask
}

#[allow(clippy::too_many_arguments)]
async fn run_with_retries_context_async<C:AsyncChat+?Sized,J:AsyncJudge+?Sized>(request:&str,reference:Option<&[u8]>,chat:&mut C,mut judge:Option<&mut J>,tries:usize,source_evidence:Option<&str>,source_plot:Option<&Json>,cheap:&CheapContext)->AgentRun {
    let source_plot=source_plot.filter(|p|!p.is_null());
    let tries = tries.max(1);
    let mut earlier:Vec<String>=Vec::new();let mut drawn=Vec::new();let mut best=None;let mut last=AgentRun::default();let mut history=Vec::new();
    // CHEAPIMPORT_STRICT_TOOLS: each later attempt is told which specs the reviewer rejected.
    let mut cheap=cheap.clone();
    for n in 1..=tries {
        let ask=if earlier.is_empty(){request.to_string()}else{retry_request(request,&earlier)};
        let maker_ask=match source_evidence {Some(evidence)=>format!("{ask}\n\n{evidence}"),None=>ask};
        let mut run=run_with_reference_contract_async(&maker_ask,reference,chat,source_plot,&cheap).await;run.tries=n;run.selected_attempt=n;
        if run.declined.is_some() {history.push(AttemptTrace::capture(n,&run,None));run.attempts=history;return run;}
        let Some(spec)=run.spec.clone() else {earlier.push(format!("no figure ({})",run.error.as_deref().unwrap_or("none made")));history.push(AttemptTrace::capture(n,&run,None));last=run;continue;};
        // Reuse the check bound to the actual final preview; no hidden rerender/model call.
        // A model verdict can never override a known application contradiction.
        if source_plot.is_some() {
            let bound=run.source_plot_check.as_ref().is_some_and(|check|
                check["generator"]==spec.id
                && check["preview_png_sha256"].as_str()==run.png.as_deref().map(trace::digest).as_deref()
                && check["preview_spec_sha256"].as_str()==Some(trace::digest(&serde_json::to_vec(&spec).unwrap_or_default()).as_str()));
            let conflict=if bound {run.source_plot_check.as_ref().and_then(source_plot_conflict)}else{Some(format!("{SOURCE_PLOT_CONFLICT} The application check is missing or does not describe the final preview/spec; no source comparison was requested."))};
            if let Some(reason)=conflict {
                run.error=Some(reason.clone());earlier.push(reason);
                history.push(AttemptTrace::capture(n,&run,None));last=run;continue;
            }
        }
        let seen=drawn.contains(&spec);drawn.push(spec.clone());
        let (verdict,judge_error)=match(judge.as_mut(),run.png.as_deref()) {
            (Some(j),Some(fig)) if reference.is_some()=>match j.judge(&judge_request_cheap(request,&spec,&cheap),fig,reference).await {Ok(v)=>(Some(v),None),Err(e)=>(None,Some(e))},
            _=>(None,None)
        };
        run.judge_turn=judge.as_mut().and_then(|j|j.take_turn_trace());
        // A rejection only about dash style yields to the pixel measurement of the source when
        // that measurement confirms every dashed and every solid stroke (rounds 26-27: the judge
        // read measured dashes as continuous lines). The judge's own reply stays in judge_turn.
        let verdict=match verdict {
            Some(v) if !v.matches => match measured_styles_overrule(&spec,&v,reference) {
                Some(evidence)=>{
                    run.steps.push(StepLog{tool:"dash_check".into(),summary:format!("source comparison objected only to dash style ({}); overruled by measurement: {evidence}",brief(&v.problems.join("; "),200))});
                    Some(Verdict{matches:true,problems:Vec::new()})
                }
                None=>Some(v),
            },
            other=>other,
        };
        run.review=verdict.clone();history.push(AttemptTrace::capture(n,&run,judge_error));
        match verdict {
            None=>{run.attempts=history;return run;},
            Some(v) if v.matches=>{run.attempts=history;return run;},
            Some(v)=>{
                if seen||n==tries {run.attempts=history;return run;}
                if cheap.strict_tools {cheap.rejected.push((spec.clone(),v.problems.clone()));}
                let why=if v.problems.is_empty(){"it does not match".to_string()}else{v.problems.join("; ")};
                earlier.push(format!("drew {}; a reviewer comparing it with the reference said: {why}",describe(&spec)));best=Some(run);
            }
        }
    }
    let mut result=best.map(|mut b:AgentRun|{b.tries=tries;b}).unwrap_or(last);result.attempts=history;result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vertex_label_takes_the_case_of_the_vertex_it_names() {
        // Round 53, trigonometry-ratios #18, the saved spec word for word: node Y labelled "y".
        let saved = serde_json::json!({"nodes": {"X": [95, 107], "Y": [313, 395], "Z": [695, 107]}, "labels": [{"at": [50, 95], "size": 52, "style": "italic", "text": "X"}, {"at": [738, 103], "size": 52, "style": "italic", "text": "Z"}, {"at": [305, 450], "size": 52, "style": "italic", "text": "y"}, {"at": [395, 62], "size": 52, "text": "50"}, {"at": [147, 298], "size": 52, "text": "30"}, {"at": [540, 310], "size": 52, "text": "40"}]});
        assert_eq!(vertex_label_case_fixes(&saved), [(2, "Y".to_string())]);
        // Side labels a, b, c sit midway along the sides, far from vertices A, B, C: unchanged.
        let sides = serde_json::json!({"nodes": {"A": [0, 0], "B": [200, 0], "C": [100, 160]},
            "labels": [{"node": "A", "offset": [-10, 0], "text": "A"}, {"at": [150, 85], "text": "a"}, {"at": [45, 85], "text": "b"}, {"at": [100, -12], "text": "c"}]});
        assert!(vertex_label_case_fixes(&sides).is_empty());
        // No other label matches its node exactly: the drawing gives no case to follow.
        let lower = serde_json::json!({"nodes": {"P": [0, 0], "Q": [100, 0]}, "labels": [{"at": [-8, 0], "text": "p"}, {"at": [108, 0], "text": "q"}]});
        assert!(vertex_label_case_fixes(&lower).is_empty());
        // Both cases exist as nodes: ambiguous, unchanged.
        let both = serde_json::json!({"nodes": {"Y": [0, 0], "y": [50, 0], "X": [200, 0]}, "labels": [{"at": [210, 0], "text": "X"}, {"at": [2, 0], "text": "y"}]});
        assert!(vertex_label_case_fixes(&both).is_empty());
    }

    #[test]
    fn a_minus_sign_on_a_grid_line_is_given_a_backing_instead_of_failing_the_figure() {
        // Holdout v14 CST #72 and R36 trig graphs: correct graphs kept as crops over a "-1" on its line.
        let diagram = serde_json::json!({"nodes":{"L":[0,200],"R":[380,200]},"segments":[{"from":"L","to":"R","color":"#999999"}],
            "labels":[{"text":"\u{2212}3","at":[40.0, 205.4],"size":18},{"text":"2","at":[80.0,150.0]}]});
        let params = serde_json::json!({"width":400.0,"height":300.0,"diagram":diagram.to_string()});
        let r = render_context("geometry-diagram", &params, false).unwrap();
        assert_eq!(binding_conflicts(&r, None).len(), 1);
        let (fixed, notes) = with_clear_minus_signs(r, false);
        assert!(binding_conflicts(&fixed, None).is_empty());
        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("white backing"));
        let saved: Json = serde_json::from_str(fixed.spec.params["diagram"].as_str().unwrap()).unwrap();
        assert_eq!((saved["labels"][0]["halo"].as_bool(), saved["labels"][1].get("halo")), (Some(true), None));
        // Nothing hidden: unchanged, no note.
        let r = render_context("geometry-diagram", &serde_json::json!({"width":400.0,"height":300.0,"diagram":serde_json::json!({"labels":[{"text":"x","at":[50,50]}]}).to_string()}), false).unwrap();
        let before = r.spec.clone();
        let (same, notes) = with_clear_minus_signs(r, false);
        assert!(notes.is_empty() && same.spec == before);
    }

    #[test]
    fn only_a_pure_dash_style_objection_can_be_weighed_against_the_measurement() {
        // Round 27, volume p2 #10 and #8, word for word.
        assert!(dash_style_only("The two hidden edges from the interior vertex H to the bottom-left and bottom-right corners are drawn dashed in image 1. In the source (image 2 and its detail panel) they look like continuous thin gray lines with no visible gaps. Only the vertical edge from the apex down to H is dashed in the source. The stroke pattern of these two edges therefore differs."));
        assert!(dash_style_only("The two slanted gray edges from the interior apex point down to the bottom-left and bottom-right corners are dashed in image 1. In the reference (image 2 and detail panel 4) they are continuous thin gray lines with no visible gaps, so a solid source edge has been drawn dashed."));
        assert!(!dash_style_only("The hidden edge is dashed but solid in the source, and the label 4 mi is missing."));
        assert!(!dash_style_only("The back-right edge is missing."));
        assert!(!dash_style_only("The rose has a narrower upper-left petal."));
        // Round 28, volume p2 #8: the second objection names no continuous or solid line.
        assert!(dash_style_only("Only the vertical hidden edge from the apex down to H is clearly dashed in the reference. Image 1 dashes all three hidden edges."));
        let spec=FigureSpec{id:"geometry-diagram".into(),params:BTreeMap::new()};
        let mixed=Verdict{matches:false,problems:vec!["Edges are dashed, the source shows continuous lines.".into(),"The angle arc at B is missing.".into()]};
        assert!(measured_styles_overrule(&spec,&mixed,Some(&[])).is_none(),"any other objection keeps the rejection");
        let pure=Verdict{matches:false,problems:vec!["Edges are dashed, the source shows continuous lines.".into()]};
        assert!(measured_styles_overrule(&spec,&pure,None).is_none(),"no reference, no measurement");
        assert!(measured_styles_overrule(&spec,&pure,Some(&[])).is_none(),"an unreadable reference settles nothing");
    }

    fn source_requiring_right_shaft_overhang()->Json{
        json!({"axis_ends":{"x_negative":"line","x_positive":"line","y_negative":"line","y_positive":"line"},"axis_overhang":{"x_negative":"not_applicable","x_positive":"yes","y_negative":"not_applicable","y_positive":"not_applicable"},"grid_spill":{"left":"not_applicable","right":"not_applicable","bottom":"not_applicable","top":"not_applicable"},"points_present":"not_applicable","point_axis_contact":{"x":"not_applicable","y":"not_applicable"},"evidence":["PRIVATE_PLOT_ASSERTION"]})
    }

    #[test]
    fn a_plot_contract_conflict_cannot_reach_the_judge_even_at_the_turn_limit(){
        struct NeverJudge;
        impl Judge for NeverJudge{fn judge(&mut self,_:&str,_:&[u8],_:Option<&[u8]>)->Result<Verdict,String>{panic!("A known application conflict reached the reviewer")}}
        let params=json!({"equations":"","arrows":false,"xmin":0,"xmax":4,"ymin":0,"ymax":4,"square":false});
        let mut commands=vec![json!({"tool":"get_figure","args":{"id":"coordinate-grid"}}).to_string(),json!({"tool":"render_figure","args":{"id":"coordinate-grid","params":params}}).to_string()];
        let fin=json!({"final":{"id":"coordinate-grid","params":params,"note":"Attempted supplied grid."}}).to_string();for _ in 0..10{commands.push(fin.clone());}
        let mut chat=Script::new(&commands.iter().map(String::as_str).collect::<Vec<_>>());let mut judge=NeverJudge;
        let source=source_requiring_right_shaft_overhang();
        let run=crate::ai::block_on(run_with_retries_context_async("copy",Some(PIC),&mut BlockingChat(&mut chat),Some(&mut BlockingJudge(&mut judge)),1,Some("PRIVATE_SOURCE_GUIDANCE"),Some(&source),&CheapContext::default()));
        assert!(run.error.as_deref().is_some_and(|e|e.starts_with(SOURCE_PLOT_CONFLICT)),"{:?}",run.error);
        assert!(run.review.is_none()&&run.judge_turn.is_none());assert_eq!(run.attempts.len(),1);
        let check=run.attempts[0].source_plot_check.as_ref().unwrap();assert!(!check["issues"].as_array().unwrap().is_empty());
        assert_eq!(check["preview_png_sha256"].as_str(),run.png.as_deref().map(trace::digest).as_deref());
        assert!(run.turns.iter().all(|t|t.turn<=t.limit&&t.limit<=MAX_STEPS+GENERIC_RECOVERY_STEPS));
    }

    #[test]
    fn a_corrected_native_plot_is_judged_without_source_assertion_leakage(){
        struct IsolatedJudge{calls:usize}
        impl Judge for IsolatedJudge{fn judge(&mut self,request:&str,_:&[u8],_:Option<&[u8]>)->Result<Verdict,String>{self.calls+=1;assert!(!request.contains("PRIVATE_PLOT_ASSERTION")&&!request.contains("PRIVATE_SOURCE_GUIDANCE")&&!request.contains("axis_overhang"));Ok(Verdict{matches:true,problems:vec![]})}}
        let bad=json!({"equations":"","arrows":false,"xmin":0,"xmax":4,"ymin":0,"ymax":4,"square":false});let mut good=bad.clone();good["x_right_extension"]=json!(0.5);
        let commands=[json!({"tool":"get_figure","args":{"id":"coordinate-grid"}}),json!({"tool":"render_figure","args":{"id":"coordinate-grid","params":bad}}),json!({"final":{"id":"coordinate-grid","params":bad,"note":"Initial supplied grid."}}),json!({"tool":"render_figure","args":{"id":"coordinate-grid","params":good}}),json!({"final":{"id":"coordinate-grid","params":good,"note":"Corrected supplied shaft."}})].map(|v|v.to_string());
        let mut chat=Script::new(&commands.iter().map(String::as_str).collect::<Vec<_>>());let mut judge=IsolatedJudge{calls:0};let source=source_requiring_right_shaft_overhang();
        let run=crate::ai::block_on(run_with_retries_context_async("copy",Some(PIC),&mut BlockingChat(&mut chat),Some(&mut BlockingJudge(&mut judge)),1,Some("PRIVATE_SOURCE_GUIDANCE"),Some(&source),&CheapContext::default()));
        assert!(run.error.is_none()&&run.review.as_ref().is_some_and(|v|v.matches),"{:?}",run.error);assert_eq!(judge.calls,1);
        assert!(run.source_plot_check.as_ref().unwrap()["issues"].as_array().unwrap().is_empty());
        assert_eq!(run.spec.as_ref().unwrap().params["x_right_extension"],json!(0.5));
        assert!(chat.seen.iter().flatten().any(|t|t.text.contains(SOURCE_PLOT_CONFLICT)));
    }

    #[test]
    fn unsafe_axis_extension_is_a_render_error_not_a_rendered_error_message(){
        let err=render("coordinate-grid",&json!({"xmin":0,"xmax":1,"xstep":180,"x_right_extension":4})).err().unwrap();
        assert!(err.contains("unsafe_axis_extension_canvas"));
    }

    #[test]
    fn actual_scatter_preview_reports_a_source_contact_contradiction_without_moving_points(){
        let mut source=source_requiring_right_shaft_overhang();source["axis_overhang"]["x_positive"]=json!("not_applicable");source["points_present"]=json!("yes");source["point_axis_contact"]["y"]=json!("yes");
        let params=json!({"axes_mode":"Manual","xmin":0,"xmax":8,"xstep":1,"ymin":0,"ymax":8,"ystep":1,"pts":"1,5","point_radius":4,"point_outline":false,"point_color":"#0000ff","fit":false,"eq":false,"rval":false});
        let rendered=render("scatterplot",&params).unwrap();let before=rendered.spec.clone();
        let check=source_plot_check("scatterplot",&rendered,Some(&source),false).unwrap();
        assert!(check["issues"].as_array().unwrap().iter().any(|i|i["feature"]=="point_axis_contact.y"),"{check}");
        assert_eq!(rendered.spec,before);assert_eq!(check["preview_png_sha256"],json!(trace::digest(&rendered.png)));
    }

    #[test]
    fn unsupported_plot_checks_do_not_turn_a_registered_geometry_template_into_a_failure(){
        let params=json!({"diagram":{"nodes":{"A":[20,20],"B":[100,100]},"segments":[{"from":"A","to":"B"}]}});
        let rendered=render("geometry-diagram",&params).unwrap();let source=source_requiring_right_shaft_overhang();
        let check=source_plot_check("geometry-diagram",&rendered,Some(&source),false).unwrap();
        assert_eq!(check["status"],"unsupported");assert_eq!(check["checked"],0);
        assert!(!check["unsupported"].as_array().unwrap().is_empty());assert!(source_plot_conflict(&check).is_none());
    }

    #[test]
    fn optional_judge_details_respect_shared_image_and_request_budgets() {
        let mib=1024*1024;
        assert!(judge_details_fit_budget([2*mib;4]));
        assert!(!judge_details_fit_budget([3*mib;4]));
        assert!(!judge_details_fit_budget([1,1,4*mib+1,1]));
        assert!(!judge_details_fit_budget([usize::MAX,1,1,1]));
    }

    /// Replays canned replies and records what the loop sent.
    struct Script {
        replies: Vec<String>,
        seen: Vec<Vec<Turn>>,
    }

    impl Script {
        fn new(replies: &[&str]) -> Script {
            Script { replies: replies.iter().rev().map(|s| s.to_string()).collect(), seen: Vec::new() }
        }

        /// Existing final/note/reviewer fixtures supply a complete inspected-and-previewed
        /// workflow. Guard regression tests use `new` to exercise deliberately missing steps.
        fn checked_finals(replies: &[&str]) -> Script {
            let mut commands = Vec::new();
            for reply in replies {
                if let Ok(v) = parse_reply(reply) {
                    if let Some(fin) = v.get("final") {
                        commands.push(json!({"tool":"get_figure","args":{"id":fin["id"]}}).to_string());
                        commands.push(json!({"tool":"render_figure","args":{"id":fin["id"],"params":fin.get("params").unwrap_or(&Json::Null)}}).to_string());
                    }
                }
                commands.push(reply.to_string());
            }
            Script::new(&commands.iter().map(String::as_str).collect::<Vec<_>>())
        }
    }

    impl Chat for Script {
        fn chat(&mut self, turns: &[Turn]) -> Result<String, String> {
            self.seen.push(turns.to_vec());
            self.replies.pop().ok_or_else(|| "script ran out".to_string())
        }
    }

    struct FallibleScript { replies:Vec<Result<String,String>>,seen:Vec<Vec<Turn>> }
    impl FallibleScript {fn new(mut replies:Vec<Result<String,String>>)->Self{replies.reverse();Self{replies,seen:vec![]}}}
    impl Chat for FallibleScript {fn chat(&mut self,turns:&[Turn])->Result<String,String>{self.seen.push(turns.to_vec());self.replies.pop().unwrap_or_else(||Err("script exhausted".into()))}}

    struct NativeScript(FallibleScript);
    impl Chat for NativeScript {
        fn chat(&mut self,turns:&[Turn])->Result<String,String>{self.0.chat(turns)}
        fn native_tools(&self)->bool{true}
    }

    #[test]
    fn field_clip_feedback_binds_actual_preview_without_changing_pixels_or_grading_the_source() {
        let params=json!({"mode":"Column directions","columns":"-1,1,1\n0,1,0\n1,1,-1",
            "slope":"","xmin":-1,"xmax":1,"ymin":-1,"ymax":1,"sample_ystep":1,"segment_length":0.3});
        let r=render_context("direction-field",&params,true).unwrap();
        let report=r.drawing.as_ref().unwrap();
        assert_eq!(report["protocol"],"direction_field_candidate_diagnostics_v1");
        assert_eq!(report["advisory_only"],true);
        assert!(report["counts"]["clipped_centerlines"].as_u64().unwrap()>0);
        let d=find("direction-field").unwrap();
        let (p,_)=build_params(d,&params);
        let ordinary=figures::to_png(&d.svg(&p),1.0).unwrap();
        assert_eq!(r.png,flatten_white(&ordinary).unwrap());
        let feedback=render_feedback_with_contract("direction-field",&r,None);
        assert!(feedback.contains(&trace::digest(&r.png)));
        assert!(feedback.contains("not a source verdict"));
        assert!(report.get("field_clip_padding").is_some_and(Json::is_object));
        assert!(feedback.contains("positive padding value alone does not prove"));
        assert!(feedback.contains("can add source-absent rows"));
        assert!(!feedback.contains("wider viewport can retain endpoints without changing"));
        let judge=judge_request("Copy the provided marks.",&r.spec);
        assert!(!judge.contains("direction_field_candidate_diagnostics_v1"));
        assert!(!judge.contains("clipped_centerlines"));
    }

    #[test]
    fn native_protocol_repairs_keep_the_normal_turn_cap_and_never_retry_transport_errors(){
        let mut replies=vec![Ok(r#"{"tool":"get_figure","args":{"id":"geometry-diagram"}}"#.into());MAX_STEPS-1];
        replies.push(Err("The figure AI must request exactly one tool.".into()));
        let mut chat=NativeScript(FallibleScript::new(replies));
        let r=run("Draw",&mut chat);
        assert!(r.error.is_some()&&r.spec.is_none());
        assert_eq!(chat.0.seen.len(),MAX_STEPS);
        assert!(!r.steps.iter().any(|s|s.tool=="retry_native_tool_reply"));
        for error in ["HTTP 401 unauthorized","HTTP 429 rate limit","Can't reach provider: timeout: global"] {
            let mut chat=NativeScript(FallibleScript::new(vec![Err(error.into())]));
            let r=run("Draw",&mut chat);assert!(r.error.is_some()&&r.spec.is_none());
            assert_eq!(chat.0.seen.len(),1);assert!(r.steps.is_empty());
        }
    }

    #[test]
    fn one_empty_answer_retries_identical_context_and_preserves_prior_tool_steps(){
        let mut chat=FallibleScript::new(vec![Ok(r#"{"tool":"get_figure","args":{"id":"geometry-diagram"}}"#.into()),Err("The AI returned no answer.".into()),Ok(r#"{"tool":"render_figure","args":{"id":"geometry-diagram","params":{}}}"#.into()),Ok(r#"{"final":{"id":"geometry-diagram","params":{},"note":"Explicit source drawing."}}"#.into())]);let r=run_with_retries("copy",Some(b"reference"),&mut chat,None,3);assert!(r.spec.is_some()&&r.error.is_none());assert_eq!(r.tries,1);assert_eq!(chat.seen.len(),4);assert_eq!(r.steps.iter().map(|s|s.tool.as_str()).collect::<Vec<_>>(),["get_figure","retry_empty_answer","render_figure","final"]);assert_eq!(chat.seen[1].len(),chat.seen[2].len());for(a,b)in chat.seen[1].iter().zip(&chat.seen[2]){assert_eq!(a.role,b.role);assert_eq!(a.text,b.text);assert_eq!(a.images,b.images);}
    }

    #[test]
    fn an_empty_answer_retry_is_once_only_and_other_provider_errors_are_not_retried(){
        let mut chat=FallibleScript::new(vec![Err("The AI returned no answer.".into()),Err("The AI returned no answer.".into())]);let r=run("new drawing",&mut chat);assert!(r.error.is_some()&&r.spec.is_none());assert_eq!(chat.seen.len(),2);assert_eq!(r.steps.len(),1);
        for e in ["HTTP 401 unauthorized","HTTP 429 rate limit","HTTP 503 upstream error","The AI returned no answer. HTTP 401"]{let mut chat=FallibleScript::new(vec![Err(e.into())]);let r=run("new drawing",&mut chat);assert!(r.error.is_some()&&r.spec.is_none());assert_eq!(chat.seen.len(),1);assert!(r.steps.is_empty());}
    }

    #[test]
    fn empty_answer_retry_cannot_exceed_the_normal_turn_budget(){
        let mut replies=vec![Ok(r#"{"tool":"get_figure","args":{"id":"geometry-diagram"}}"#.into());MAX_STEPS-1];replies.extend([Err("The AI returned no answer.".into()),Ok(r#"{"final":{"id":"geometry-diagram","params":{},"note":"Should not be called."}}"#.into())]);let mut chat=FallibleScript::new(replies);let r=run("new drawing",&mut chat);assert!(r.spec.is_none()&&r.error.is_some());assert_eq!(chat.seen.len(),MAX_STEPS);assert!(!r.steps.iter().any(|s|s.tool=="retry_empty_answer"));
    }

    /// A figure with at least one numeric parameter, so range checks have something to bite on.
    fn numeric_figure() -> (&'static FigureDef, ParamDef) {
        registry()
            .iter()
            .find_map(|d| (d.params)().into_iter().find(|p| matches!(p.kind, Kind::Float { .. })).map(|p| (d, p)))
            .expect("some figure has a float param")
    }

    #[test]
    fn full_loop_lists_reads_renders_and_finishes() {
        let (d, p) = numeric_figure();
        let id = d.id;
        let render = format!(r#"{{"tool":"render_figure","args":{{"id":"{id}","params":{{}}}}}}"#);
        let fin = format!(r#"{{"final":{{"id":"{id}","params":{{}},"note":"done"}}}}"#);
        let get = format!(r#"{{"tool":"get_figure","args":{{"id":"{id}"}}}}"#);
        let mut chat = Script::new(&[r#"{"tool":"list_figures","args":{}}"#, &get, &render, &fin]);
        let run = run("anything", &mut chat);
        assert!(run.error.is_none(), "{:?}", run.error);
        let spec = run.spec.expect("spec");
        assert_eq!(spec.id, id);
        assert!(spec.params.contains_key(p.key));
        assert!(run.png.as_ref().is_some_and(|b| b.starts_with(b"\x89PNG")));
        assert_eq!(run.note, "done");
        assert_eq!(run.steps.iter().map(|s| s.tool.as_str()).collect::<Vec<_>>(), ["list_figures", "get_figure", "render_figure", "final"]);
        // The render result came back to the model with the picture attached.
        let last = chat.seen.last().unwrap().last().unwrap();
        assert_eq!(last.role, "user");
        assert_eq!(last.images.len(), 1);
    }

    #[test]
    fn inspecting_one_generator_does_not_authorize_another_generator() {
        let render=r#"{"tool":"render_figure","args":{"id":"geometry-diagram","params":{}}}"#;
        let fin=r#"{"final":{"id":"geometry-diagram","params":{},"note":"Explicit drawing."}}"#;
        let mut chat=Script::new(&[r#"{"tool":"get_figure","args":{"id":"normal-curve"}}"#,render,render,fin]);
        let r=run_with_reference("copy",Some(PIC),&mut chat);
        assert!(r.spec.is_some() && r.error.is_none());
        assert_eq!(r.steps.iter().map(|s|s.tool.as_str()).collect::<Vec<_>>(),["get_figure","get_figure","render_figure","final"]);
        assert!(r.steps[1].summary.contains("submitted figure not rendered"));
        let guard=chat.seen[2].last().unwrap();
        assert!(guard.images.is_empty());
        assert!(guard.text.contains("geometry-diagram") && guard.text.contains("NO arc"));
        assert_eq!(chat.seen[3].last().unwrap().images.len(),1);
    }

    #[test]
    fn a_direct_final_gets_its_own_schema_and_actual_preview_before_confirmation() {
        let fin=r#"{"final":{"id":"geometry-diagram","params":{},"note":"Explicit drawing."}}"#;
        let mut chat=Script::new(&[fin,fin,fin]);
        let r=run("drawing",&mut chat);
        assert!(r.error.is_none() && r.spec.is_some());
        assert_eq!(r.steps.iter().map(|s|s.tool.as_str()).collect::<Vec<_>>(),["get_figure","render_figure","final"]);
        assert!(chat.seen[1].last().unwrap().images.is_empty());
        assert_eq!(chat.seen[2].last().unwrap().images.len(),1);
        let recorded:FigureSpec=serde_json::from_str(r.steps[1].summary.split_once("; spec=").unwrap().1).unwrap();
        assert_eq!(Some(recorded),r.spec);
    }

    #[test]
    fn changed_final_parameters_are_shown_with_semantics_before_acceptance() {
        let original=json!({"diagram":{"nodes":{"A":[30,30],"B":[170,130]},"segments":[{"from":"A","to":"B"}]}});
        let changed=json!({"diagram":{"nodes":{"A":[30,30],"B":[170,130]},"segments":[{"from":"A","to":"B"}],"labels":[{"at":[100,80],"text":"d"}]}});
        let draw=json!({"tool":"render_figure","args":{"id":"geometry-diagram","params":original}}).to_string();
        let fin=json!({"final":{"id":"geometry-diagram","params":changed,"note":"Moved literal text."}}).to_string();
        let mut chat=Script::new(&[r#"{"tool":"get_figure","args":{"id":"geometry-diagram"}}"#,&draw,&fin,&fin]);
        let r=run_with_reference("copy",Some(PIC),&mut chat);
        assert_eq!(r.steps.iter().map(|s|s.tool.as_str()).collect::<Vec<_>>(),["get_figure","render_figure","render_figure","final"]);
        let preview=chat.seen[3].last().unwrap();
        assert_eq!(preview.images.len(),1);
        assert!(preview.text.contains("Authored geometry semantics") && preview.text.contains("Free text"));
        assert_eq!(preview.images[0],r.png.unwrap());
        let recorded:FigureSpec=serde_json::from_str(r.steps[2].summary.split_once("; spec=").unwrap().1).unwrap();
        assert_eq!(Some(recorded),r.spec);
    }

    #[test]
    fn schema_and_final_preview_recovery_share_one_global_turn_cap() {
        let get=r#"{"tool":"get_figure","args":{"id":"normal-curve"}}"#;
        let fin=r#"{"final":{"id":"geometry-diagram","params":{},"note":"Explicit drawing."}}"#;
        let mut replies=vec![get;MAX_STEPS-1];replies.extend([fin,fin,fin]);
        let mut chat=Script::new(&replies);
        let r=run("drawing",&mut chat);
        assert!(r.spec.is_some() && r.error.is_none());
        assert_eq!(chat.seen.len(),MAX_STEPS+GENERIC_RECOVERY_STEPS);
        let mut replies=vec![get;MAX_STEPS-1];
        let changed=r#"{"final":{"id":"geometry-diagram","params":{"width":500},"note":"Another drawing."}}"#;
        replies.extend([fin,fin,changed,changed]);
        let mut chat=Script::new(&replies);
        let r=run("drawing",&mut chat);
        assert_eq!(chat.seen.len(),MAX_STEPS+GENERIC_RECOVERY_STEPS);
        assert!(r.error.is_some() && r.spec.is_none(),"unconfirmed previews alone cannot become the result");
        assert!(r.steps.iter().all(|s|s.tool!="final"),"unconfirmed final delta is not accepted");
        let draw=r#"{"tool":"render_figure","args":{"id":"geometry-diagram","params":{}}}"#;
        let mut replies=vec![r#"{"tool":"get_figure","args":{"id":"geometry-diagram"}}"#,draw];
        replies.extend(std::iter::repeat_n(get,MAX_STEPS-3));
        replies.extend([changed,changed,changed]);
        // The first changed final is previewed and the next confirms it, so instead change
        // each later final again to test the global cap without accepting unseen deltas.
        let later=r#"{"final":{"id":"geometry-diagram","params":{"width":600},"note":"Later drawing."}}"#;
        let unseen=r#"{"final":{"id":"geometry-diagram","params":{"width":700},"note":"Unseen drawing."}}"#;
        let n=replies.len();replies[n-2]=later;replies[n-1]=unseen;
        let mut chat=Script::new(&replies);let r=run("drawing",&mut chat);
        assert_eq!(chat.seen.len(),MAX_STEPS+GENERIC_RECOVERY_STEPS);
        assert!(r.note.contains("turn limit"));
        assert_eq!(r.spec.unwrap().params["width"],json!(390.0),"the prior explicit render remains the fallback");
    }

    #[test]
    fn a_reference_decline_inspects_generic_geometry_once_then_can_render(){
        let render=r#"{"tool":"render_figure","args":{"id":"geometry-diagram","params":{}}}"#;let fin=r#"{"final":{"id":"geometry-diagram","params":{},"note":"Copied the explicit visible drawing."}}"#;
        let mut chat=Script::new(&[r#"{"tool":"get_figure","args":{"id":"prism"}}"#,r#"{"cannot":"This specialized view has no source marks."}"#,render,fin]);let r=run_with_reference("copy a supplied diagram",Some(b"reference"),&mut chat);assert_eq!(r.spec.unwrap().id,"geometry-diagram");assert!(r.declined.is_none());assert_eq!(r.steps.iter().filter(|s|s.tool=="discover_fallback").count(),1);assert!(chat.seen[2].last().unwrap().text.contains("ellipses"));assert!(chat.seen[2].last().unwrap().text.contains("do not invent"));assert_eq!(chat.seen.len(),4);
    }

    #[test]
    fn a_last_turn_decline_has_only_two_reserved_recovery_turns(){
        let get=r#"{"tool":"get_figure","args":{"id":"cylinder"}}"#;let mut replies=vec![get;MAX_STEPS-1];replies.extend([r#"{"cannot":"The specialized schema lacks the printed line."}"#,r#"{"tool":"render_figure","args":{"id":"geometry-diagram","params":{}}}"#,r#"{"final":{"id":"geometry-diagram","params":{},"note":"Explicit drawing."}}"#]);let mut chat=Script::new(&replies);let r=run_with_reference("copy",Some(b"reference"),&mut chat);assert!(r.spec.is_some());assert_eq!(chat.seen.len(),MAX_STEPS+GENERIC_RECOVERY_STEPS);
    }

    #[test]
    fn generic_inspection_does_not_create_repeated_decline_loops_or_text_request_cost(){
        let cannot=r#"{"cannot":"The visible source is not representable."}"#;let mut chat=Script::new(&[cannot,cannot]);let r=run_with_reference("copy",Some(b"reference"),&mut chat);assert!(r.declined.is_some());assert_eq!(chat.seen.len(),2);assert_eq!(r.steps.iter().filter(|s|s.tool=="discover_fallback").count(),1);
        let mut chat=Script::new(&[r#"{"tool":"get_figure","args":{"id":"geometry-diagram"}}"#,cannot]);let r=run_with_reference("copy",Some(b"reference"),&mut chat);assert!(r.declined.is_some());assert_eq!(chat.seen.len(),2);assert!(!r.steps.iter().any(|s|s.tool=="discover_fallback"));
        let mut chat=Script::new(&[cannot]);let r=run("new drawing",&mut chat);assert!(r.declined.is_some());assert_eq!(chat.seen.len(),1);
    }

    #[test]
    fn out_of_range_and_unknown_params_are_reported_back() {
        let (d, p) = numeric_figure();
        let Kind::Float { max, .. } = p.kind else { unreachable!() };
        let over = json!({ p.key: max + 1000.0, "no_such_param": 1 });
        let (params, notes) = build_params(d, &over);
        assert_eq!(params.f(p.key), max);
        assert!(notes.iter().any(|n| n.contains("no_such_param")), "{notes:?}");
        assert!(notes.iter().any(|n| n.contains(p.key) && n.contains("asked")), "{notes:?}");
    }

    #[test]
    fn wrong_type_keeps_default_and_says_so() {
        let (d, p) = numeric_figure();
        let (params, notes) = build_params(d, &json!({ p.key: "lots" }));
        assert_eq!(params.f(p.key), figures::start_params(d).f(p.key));
        assert!(notes.iter().any(|n| n.contains("wrong type")), "{notes:?}");
    }

    #[test]
    fn source_coordinate_default_covers_omitted_null_invalid_and_effective_schema() {
        let d=find("coordinate-grid").unwrap();
        for over in [Json::Null,json!({}),json!({"show_answers":null}),json!({"show_answers":"true"}),json!({"show_answers":1}),json!({"show_answers":[]}),json!("invalid params")] {
            let(p,notes)=build_params_context(d,&over,true);
            assert!(!p.b("show_answers"),"{over}: {notes:?}");
            if over.get("show_answers").is_some() {
                assert!(notes.iter().any(|n|n.contains("show_answers")&&n.contains("wrong type")&&n.contains("default false")),"{notes:?}");
            }
        }
        let source=tool_get_context(&json!({"id":"coordinate-grid"}),true).unwrap();
        let flag=source.lines().find(|l|l.trim_start().starts_with("show_answers (")).unwrap();
        assert!(flag.contains("default false"),"{flag}");
        assert!(source.contains("omitted, null or invalid")&&source.contains("explicit boolean value is preserved"));
        let rendered=render_args_context(&json!({"id":"coordinate-grid","params":{"equations":"","show_answers":null}}),true).unwrap();
        assert_eq!(rendered.spec.params["show_answers"],false);
        let feedback=render_feedback_with_contract("coordinate-grid",&rendered,None);
        assert!(feedback.contains("\"show_answers\":false")&&feedback.contains("default false"));
    }

    #[test]
    fn source_coordinate_default_preserves_explicit_flags_givens_and_legacy_defaults() {
        let d=find("coordinate-grid").unwrap();
        let over=json!({"show_answers":true,"equations":"y > x","points":"1,2","student_shading":true,"eq_labels":true,"endpoints":true});
        let(source,notes)=build_params_context(d,&over,true);
        let(legacy,old_notes)=build_params(d,&over);
        assert!(source.b("show_answers")&&source.b("student_shading")&&source.b("eq_labels"));
        assert_eq!(source.s("equations"),"y > x");assert_eq!(source.s("points"),"1,2");
        assert_eq!(source.0,legacy.0);assert_eq!(notes,old_notes);
        let mut explicit_off=over.clone();explicit_off["show_answers"]=json!(false);
        let(off,_)=build_params_context(d,&explicit_off,true);
        assert!(!off.b("show_answers"));assert!(off.b("student_shading"));assert_eq!(off.s("equations"),"y > x");assert_eq!(off.s("points"),"1,2");
        assert!(figures::start_params(d).b("show_answers"));
        let(legacy,_)=build_params(d,&json!({}));assert!(legacy.b("show_answers"));
        let schema=tool_get(&json!({"id":"coordinate-grid"})).unwrap();
        assert!(schema.lines().find(|l|l.trim_start().starts_with("show_answers (")).unwrap().contains("default true"));
        assert!(!schema.contains("Source-copy context:"));
        assert_eq!(render_args(&json!({"id":"coordinate-grid","params":{"equations":""}})).unwrap().spec.params["show_answers"],true);
        assert_eq!(render_png("coordinate-grid",&json!({"equations":""})).unwrap().0.params["show_answers"],true);
        for other in registry().iter().filter(|other|other.id!="coordinate-grid") {
            let(a,an)=build_params_context(other,&Json::Null,true);let(b,bn)=build_params(other,&Json::Null);
            assert_eq!(a.0,b.0,"{}",other.id);assert_eq!(an,bn);
            assert_eq!(tool_get_context(&json!({"id":other.id}),true).unwrap(),tool_get(&json!({"id":other.id})).unwrap());
        }
    }

    #[test]
    fn source_coordinate_preview_and_final_share_effective_params_and_pixels() {
        let get=r#"{"tool":"get_figure","args":{"id":"coordinate-grid"}}"#;
        let draw=r#"{"tool":"render_figure","args":{"id":"coordinate-grid","params":{"equations":"","points":""}}}"#;
        // Explicit false is the same effective spec as the omitted source default.
        let finish=r#"{"final":{"id":"coordinate-grid","params":{"equations":"","points":"","show_answers":false},"note":"Blank supplied grid."}}"#;
        let mut chat=Script::new(&[get,draw,finish]);let run=run_with_reference("Copy a blank grid.",Some(PIC),&mut chat);
        assert!(run.error.is_none(),"{:?}",run.error);assert_eq!(chat.seen.len(),3);
        assert_eq!(run.steps.iter().map(|s|s.tool.as_str()).collect::<Vec<_>>(),["get_figure","render_figure","final"]);
        let feedback=chat.seen[2].last().unwrap();
        assert!(feedback.text.contains("\"show_answers\":false"));
        let used=serde_json::Deserializer::from_str(feedback.text.split_once("Values used: ").unwrap().1).into_iter::<Json>().next().unwrap().unwrap();
        let spec=run.spec.as_ref().unwrap();assert_eq!(used,json!(spec.params));assert_eq!(spec.params["show_answers"],false);
        assert_eq!(feedback.images,vec![run.png.clone().unwrap()]);
        assert!(feedback.text.contains(&trace::digest(run.png.as_deref().unwrap())));
        let ordinary=render("coordinate-grid",&json!({"equations":"","points":"","show_answers":false})).unwrap();
        assert_eq!(Some(ordinary.spec),run.spec);assert_eq!(Some(ordinary.png),run.png);
        let final_input=run.turns.last().unwrap().appended_messages.last().unwrap();
        assert_eq!(final_input.image_sha256,vec![trace::digest(run.png.as_deref().unwrap())]);
    }

    #[test]
    fn source_coordinate_direct_final_and_explicit_true_delta_receive_matching_previews() {
        let finish=r#"{"final":{"id":"coordinate-grid","params":{"equations":"","points":""},"note":"Blank source grid."}}"#;
        let mut chat=Script::new(&[finish,finish,finish]);let run=run_with_reference("Copy.",Some(PIC),&mut chat);
        assert!(run.error.is_none(),"{:?}",run.error);assert_eq!(run.spec.as_ref().unwrap().params["show_answers"],false);
        assert!(chat.seen[1].last().unwrap().text.contains("default false"));
        let preview=chat.seen[2].last().unwrap();assert!(preview.text.contains("\"show_answers\":false"));assert_eq!(preview.images,vec![run.png.unwrap()]);

        let get=r#"{"tool":"get_figure","args":{"id":"coordinate-grid"}}"#;
        let draw=r#"{"tool":"render_figure","args":{"id":"coordinate-grid","params":{"equations":"y > x"}}}"#;
        let explicit=r#"{"final":{"id":"coordinate-grid","params":{"equations":"y > x","show_answers":true},"note":"Explicit provided shaded region."}}"#;
        let mut chat=Script::new(&[get,draw,explicit,explicit]);let run=run_with_reference("Copy the supplied shaded region.",Some(PIC),&mut chat);
        assert!(run.error.is_none(),"{:?}",run.error);assert_eq!(run.spec.as_ref().unwrap().params["show_answers"],true);
        assert_eq!(run.steps.iter().map(|s|s.tool.as_str()).collect::<Vec<_>>(),["get_figure","render_figure","render_figure","final"]);
        let prior=chat.seen[2].last().unwrap();let final_preview=chat.seen[3].last().unwrap();
        assert!(prior.text.contains("\"show_answers\":false")&&final_preview.text.contains("\"show_answers\":true"));
        assert_ne!(prior.images,final_preview.images,"an explicit true request must be rendered, not patched after preview");
        assert_eq!(final_preview.images,vec![run.png.unwrap()]);
    }

    #[test]
    fn source_coordinate_turn_limit_fallback_keeps_the_previewed_context_default() {
        let get=r#"{"tool":"get_figure","args":{"id":"coordinate-grid"}}"#;
        let draw=r#"{"tool":"render_figure","args":{"id":"coordinate-grid","params":{"equations":"","show_answers":"invalid"}}}"#;
        let mut commands=vec![get,draw];commands.extend(std::iter::repeat_n(get,MAX_STEPS-2));
        for reference in [None,Some(PIC)] {
            let mut chat=Script::new(&commands);let run=run_with_reference("Draw.",reference,&mut chat);
            assert_eq!(chat.seen.len(),MAX_STEPS);assert!(run.note.contains("turn limit"));assert!(run.error.is_none());
            let expected=!reference.is_some();assert_eq!(run.spec.as_ref().unwrap().params["show_answers"],expected);
            let preview=chat.seen[2].last().unwrap();assert_eq!(preview.images,vec![run.png.unwrap()]);
            assert!(preview.text.contains(&format!("\"show_answers\":{expected}"))&&preview.text.contains(&format!("default {expected}")));
        }
    }

    #[test]
    fn source_coordinate_default_survives_actual_native_get_render_finish_wire() {
        let call=|id:&str,name:&str,args:Json|(200,json!({"choices":[{"finish_reason":"tool_calls","message":{"content":null,"tool_calls":[{"id":id,"type":"function","function":{"name":name,"arguments":args.to_string()}}]}}]}).to_string());
        let(base,server)=crate::ai::tests::stub_relay(vec![
            call("get","get_figure",json!({"id":"coordinate-grid"})),
            call("render","render_figure",json!({"id":"coordinate-grid","params":{"equations":"","points":""}})),
            call("finish","finish_figure",json!({"id":"coordinate-grid","params":{"equations":"","points":""},"note":"Synthetic blank source grid."})),
        ]);
        let cfg=AiCfg{provider:"custom".into(),base,native_tools:true,..AiCfg::default()};
        let mut chat=ModelChat::new(&cfg);
        // Exercise real native translation and source context, without source observation or a judge call.
        let mut run=crate::ai::block_on(run_with_retries_async("Copy this synthetic grid.",Some(PIC),&mut chat,None::<&mut ModelJudge<'_>>,1));
        let sent=server.join().unwrap();assert_eq!(sent.len(),3);
        assert!(run.error.is_none(),"{:?}",run.error);assert_eq!(run.spec.as_ref().unwrap().params["show_answers"],false);
        for(turn,name)in run.turns.iter().zip(["get_figure","render_figure","finish_figure"]) {
            assert_eq!(turn.provider_reply.as_ref().unwrap()["choice"]["message"]["tool_calls"][0]["function"]["name"],name);
            assert!(turn.error.is_none());
        }
        let schema_wire:Json=serde_json::from_str(&sent[1].1).unwrap();
        let preview_wire:Json=serde_json::from_str(&sent[2].1).unwrap();
        let tool_content=|request:&Json,id:&str|request["messages"].as_array().unwrap().iter().find(|m|m["role"]=="tool"&&m["tool_call_id"]==id).unwrap()["content"].as_str().unwrap().to_string();
        assert!(tool_content(&schema_wire,"get").contains("default false"));
        assert!(tool_content(&preview_wire,"render").contains("\"show_answers\":false"));
        let final_input=run.turns[2].appended_messages.last().unwrap();
        assert_eq!(final_input.image_sha256,vec![trace::digest(run.png.as_deref().unwrap())]);
        assert!(final_input.text.contains("\"show_answers\":false"));
        write_trace_fixture("source-coordinate-default-native",&mut run);
    }

    #[test]
    fn whole_provided_field_border_guidance_is_source_only() {
        for native in [false,true] {
            assert!(system_prompt(true,native).contains(PROVIDED_FIELD_BORDERS));
            assert!(!system_prompt(false,native).contains(PROVIDED_FIELD_BORDERS));
        }
        assert!(PROVIDED_FIELD_BORDERS.contains("all four borders")&&PROVIDED_FIELD_BORDERS.contains("Half-segments")&&PROVIDED_FIELD_BORDERS.contains("not cosmetic"));
    }

    #[test]
    fn structured_diagram_tool_object_is_saved_editably_and_invalid_topology_is_an_error() {
        let diagram=json!({"nodes":{"A":[30,30],"B":[170,130]},"segments":[{"from":"A","to":"B","label":"x + 1"}]});
        let r=render("geometry-diagram",&json!({"diagram":diagram})).unwrap();assert!(r.notes.is_empty(),"{:?}",r.notes);assert_eq!(serde_json::from_str::<Json>(r.spec.params["diagram"].as_str().unwrap()).unwrap(),diagram);assert!(r.png.starts_with(b"\x89PNG"));
        let err=render("geometry-diagram",&json!({"diagram":{"nodes":{"A":[30,30]},"segments":[{"from":"A","to":"missing"}]}})).err().unwrap();assert!(err.contains("Unknown node"));
        let r=render("polar-grid",&json!({"curve_points":{"paths":[[[1,0],[0,1],[-1,0]]]}})).unwrap();assert!(r.notes.is_empty());assert!(r.spec.params["curves"].as_str().unwrap().is_empty());
        let cubic=json!({"paths":[{"start":[0,0],"segments":[[[0,1],[1,1],[1,0]]]}]});
        let r=render("polar-grid",&json!({"curve_beziers":cubic})).unwrap();assert!(r.notes.is_empty(),"{:?}",r.notes);
        assert_eq!(serde_json::from_str::<Json>(r.spec.params["curve_beziers"].as_str().unwrap()).unwrap(),cubic);
        assert!(r.spec.params["curves"].as_str().unwrap().is_empty()&&r.spec.params["curve_points"].as_str().unwrap().is_empty());
        let r=render("direction-field",&json!({"segments":[[-1,-0.1,-1,0.1],[0,0,0.2,0.3],[1,1,1.3,0.8]]})).unwrap();assert!(r.notes.is_empty());assert_eq!(figures::data::read(r.spec.params["segments"].as_str().unwrap(),4).rows.len(),3);
        let r=render("scatterplot",&json!({"pts":[[1,2],[3,4],[5,6]]})).unwrap();assert!(r.notes.is_empty());assert_eq!(figures::data::pairs(r.spec.params["pts"].as_str().unwrap()).len(),3);
    }

    /// Optional local fixture export; this exercises the same tools as an agent with no model,
    /// network, source answers or bank writes. Inputs are generic drawing regressions.
    #[test]
    fn editable_source_figure_fixture_suite() {
        let cases=vec![
            ("geometry-disjoint-markers","geometry-diagram",json!({"width":550,"height":320,"diagram":{"nodes":{"A":[50,80],"B":[190,80],"C":[120,250],"D":[320,80],"E":[470,80],"F":[395,250]},"segments":[{"from":"A","to":"B","label":"2p + 1"},{"from":"B","to":"C"},{"from":"C","to":"A","label":"7"},{"from":"D","to":"E","label":"11"},{"from":"E","to":"F"},{"from":"F","to":"D","label":"q"}],"angles":[{"vertex":"A","from":"B","to":"C","arcs":2},{"vertex":"B","from":"A","to":"C","arcs":1},{"vertex":"D","from":"E","to":"F","arcs":1},{"vertex":"E","from":"D","to":"F","arcs":2}]}})),
            ("geometry-interior-dimension","geometry-diagram",json!({"width":480,"height":350,"diagram":{"nodes":{"A":[90,80],"B":[90,260],"C":[360,260],"D":[90,165],"E":[225,260]},"segments":[{"from":"A","to":"B","label":"m"},{"from":"B","to":"C","label":"n + 2"},{"from":"C","to":"A"},{"from":"D","to":"E","label":"?"}],"angles":[{"vertex":"B","from":"A","to":"C","right":true,"color":"#ff0000"}],"dimensions":[{"from":"A","to":"C","offset":-35,"label":"k","ends":"arrows_and_ticks","color":"#0000ff"}],"labels":[{"node":"A","offset":[0,-14],"text":"A"},{"node":"D","offset":[-18,0],"text":"D"},{"node":"E","offset":[0,24],"text":"E"}]}})),
            ("angles-plain","angles",json!({"ray2":"50","ray1_line":"Line","ray2_line":"Line","show_arcs":false,"vertex_dot":false,"measure_labels":false,"letters":false,"shade":false,"right":false,"sector_text":"1 = b; 3 = 50°","label_radius":32})),
            ("angles-reflex-square","angles",json!({"ray2":"35","ray3":"90","ray_count":3,"around":true,"show_arcs":false,"vertex_dot":false,"measure_labels":false,"letters":false,"shade":false,"right":false,"arcs1":"3","sector_text":"1 = t; 2 = s; 3 = 270°","right_marks":"0,90","right_color":"#ff0000"})),
            ("polar-blank","polar-grid",json!({})),
            ("polar-sampled-given","polar-grid",json!({"curve_points":{"paths":[[[0,0],[1,1],[1.4,2],[1,3],[0,3.4],[-1,3],[-1.4,2],[-1,1],[0,0]]]}})),
            ("scatter-manual-large","scatterplot",json!({"axes_mode":"Manual","xmin":0,"xmax":12,"xstep":1,"ymin":0,"ymax":6000000,"ystep":1000000,"x_ticks":"2,4,6,8,10","y_ticks":"1000000,2000000,3000000,4000000,5000000","pts":"1,4900000\n2,3300000\n4,2100000\n6,1100000\n8,600000\n10,200000","fit":false,"eq":false,"rval":false,"zero_labels":false,"grid_directions":"Both","grid_color":"#777777","point_color":"#0000ff","point_outline":false,"square_plot":true,"tick_marks":false,"axis_width":1,"x_title":"","y_title":""})),
            ("coordinate-blank-fractions","coordinate-grid",json!({"equations":"","xmin":0,"xmax":2.25,"xstep":0.25,"ymin":-5,"ymax":5,"ystep":1,"xunits":"Multiples of π","xnum":"Every 2nd line","origin_zero":false,"vertical_grid":"Light","horizontal_grid":"Standard","stacked_fractions":true,"number_font":"Serif","axis_width":1,"x_left_end":"Line arrow","x_right_end":"Line arrow","y_bottom_end":"Line arrow","y_top_end":"Line arrow","xlabel":"","ylabel":""})),
            ("normal-unlabelled","normal-curve",json!({"region":"None","ticks":"None","tick_direction":"Above","show_prob":false,"title":"","x_title":""})),
            ("field-observed-columns","direction-field",json!({"mode":"Column directions","columns":[[-4,1,5],[-3.5,1,4.5],[-3,1,4],[-2.5,1,3.5],[-2,1,3],[-1.5,1,2.5],[-1,1,2],[-0.5,1,1.5],[0,1,1],[0.5,1,0.5],[1,1,0],[1.5,1,-0.5],[2,1,-1],[2.5,1,-1.5],[3,1,-2],[3.5,1,-2.5],[4,1,-3]],"sample_ystep":0.5,"segment_length":0.28})),
            ("geometry-projected-round-solid","geometry-diagram",json!({"width":390,"height":340,"diagram":{"nodes":{"top":[180,65],"bottom":[180,205],"tl":[80,65],"tr":[280,65],"bl":[80,205],"br":[280,205],"L":[245,280],"control":[210,255],"target":[230,205]},"ellipses":[{"center":"top","rx":100,"ry":25},{"center":"bottom","rx":100,"ry":25}],"segments":[{"from":"tl","to":"bl"},{"from":"tr","to":"br"},{"from":"bottom","to":"br","style":"dotted","color":"#ff0000"}],"paths":[{"nodes":["L","control","target"],"kind":"quadratic","arrows":"end"}],"labels":[{"node":"L","offset":[0,18],"text":"r cm"},{"at":[310,140],"text":"h cm"}]}})),
            ("field-pi-labels","direction-field",json!({"mode":"Column directions","columns":[[-std::f64::consts::PI,1,0],[-std::f64::consts::PI/2.0,1,1],[0,1,0],[std::f64::consts::PI/2.0,1,-1],[std::f64::consts::PI,1,0]],"sample_ystep":0.5,"xstep":std::f64::consts::PI/2.0,"x_number_format":"Multiples of π","number_font":"Serif","stacked_fractions":true})),
            ("grid-independent-subdivisions","coordinate-grid",json!({"equations":"","xmin":0,"xmax":3.25,"xstep":0.5,"ymin":-4,"ymax":4,"ystep":1,"xunits":"Multiples of π","origin_zero":false,"vertical_grid":"Light","horizontal_grid":"Standard","x_minor":2,"y_minor":0,"stacked_fractions":true,"number_font":"Serif","axis_width":1,"xlabel":"","ylabel":""})),
            ("angles-near-vertex-labels","angles",json!({"ray2":"45","ray3":"180","ray_count":3,"turn":12,"show_arcs":false,"vertex_dot":false,"letters":false,"shade":false,"right":false,"label_radius":10,"measure_labels":false,"sector_text":"1 = 45°; 2 = q","label_font":"Sans"})),
            ("geometry-concurrent-bound-sectors","geometry-diagram",json!({"width":400,"height":310,"diagram":{"nodes":{"O":[190,145],"A":[290,145],"B":[230,45],"C":[285,70]},"lines":[{"id":"east","through":"O","toward":"A","back":125,"forward":125,"arrows":"both"},{"id":"steep","through":"O","toward":"B","back":115,"forward":115,"arrows":"both"},{"id":"diagonal","through":"O","toward":"C","back":115,"forward":115,"arrows":"both"}],"angles":[{"vertex":"O","from":"east:forward","to":"diagonal:forward","arcs":0,"label":"u","label_size":15,"label_radius":25},{"vertex":"O","from":"diagonal:forward","to":"steep:forward","arcs":0,"label":"v","label_size":15,"label_radius":30}]}})),
            ("geometry-narrow-bound-label","geometry-diagram",json!({"width":390,"height":300,"font":"Sans","diagram":{"nodes":{"O":[180,235],"A":[140,25],"B":[200,15]},"segments":[{"from":"O","to":"A","arrows":"end"},{"from":"O","to":"B","arrows":"end"}],"angles":[{"vertex":"O","from":"A","to":"B","arcs":0,"label":"q","label_size":14,"label_radius":12}]}})),
            ("geometry-ellipse-ports","geometry-diagram",json!({"width":390,"height":300,"diagram":{"nodes":{"T":[180,60],"B":[180,210]},"ellipses":[{"id":"top","center":"T","rx":105,"ry":28},{"id":"base","center":"B","rx":105,"ry":28,"ports":{"tip":-25}}],"segments":[{"from":"top:left","to":"base:left"},{"from":"top:right","to":"base:right"},{"from":"base:center","to":"base:tip","style":"dashed","color":"#ff0000"}],"labels":[{"at":[245,265],"text":"r units"}]}})),
        ];
        let out=crate::env_var("VERSHION_LOCAL_FIGURE_FIXTURES_OUT").ok().map(std::path::PathBuf::from);
        if let Some(out)=&out{std::fs::create_dir_all(out).unwrap();}
        for (name,id,over) in cases {
            let r=render(id,&over).unwrap_or_else(|e|panic!("{name}: {e}"));assert!(r.notes.is_empty(),"{name}: {:?}",r.notes);let d=find(id).unwrap();let loaded=crate::figures::spec::params_from_spec(d,&r.spec);let svg=d.svg(&loaded);assert!(figures::to_png(&svg,1.0).is_ok(),"{name}: saved spec redraws");
            if let Some(out)=&out{std::fs::write(out.join(format!("{name}.png")),&r.png).unwrap();std::fs::write(out.join(format!("{name}.svg")),svg).unwrap();std::fs::write(out.join(format!("{name}.spec.json")),serde_json::to_vec_pretty(&r.spec).unwrap()).unwrap();}
        }
    }

    #[test]
    #[ignore = "requires VERSHION_LOCAL_FIGURE_REPLAY_IN and VERSHION_LOCAL_FIGURE_FIXTURES_OUT"]
    fn render_saved_figure_specs_from_local_manifest() {
        let input=crate::env_var("VERSHION_LOCAL_FIGURE_REPLAY_IN").expect("local manifest path");let out=std::path::PathBuf::from(crate::env_var("VERSHION_LOCAL_FIGURE_FIXTURES_OUT").expect("local fixture output directory"));std::fs::create_dir_all(&out).unwrap();let rows:Json=serde_json::from_slice(&std::fs::read(input).unwrap()).unwrap();
        for row in rows.as_array().unwrap(){let spec:FigureSpec=serde_json::from_value(row["spec"].clone()).unwrap();let name=row["name"].as_str().unwrap();assert!(name.chars().all(|c|c.is_ascii_alphanumeric()||c=='-'||c=='_'));let mut params=Json::Object(spec.params.into_iter().collect());if let Some(over)=row["overrides"].as_object(){for(k,v)in over{params[k]=v.clone();}}let r=render(&spec.id,&params).unwrap();assert!(r.notes.is_empty(),"{name}: {:?}",r.notes);let d=find(&spec.id).unwrap();let svg=d.svg(&crate::figures::spec::params_from_spec(d,&r.spec));if let Some(g)=&r.geometry{std::fs::write(out.join(format!("{name}.semantics.json")),serde_json::to_vec_pretty(g).unwrap()).unwrap();}if let Some(drawing)=&r.drawing{std::fs::write(out.join(format!("{name}.drawing.json")),serde_json::to_vec_pretty(drawing).unwrap()).unwrap();}std::fs::write(out.join(format!("{name}.png")),r.png).unwrap();std::fs::write(out.join(format!("{name}.svg")),svg).unwrap();std::fs::write(out.join(format!("{name}.spec.json")),serde_json::to_vec_pretty(&r.spec).unwrap()).unwrap();}
    }

    #[test]
    fn geometry_semantics_reach_the_tool_reviewer_and_persist_as_conditional_notes(){
        let diagram=json!({"nodes":{"O":[120,120],"A":[125,20],"B":[108,220]},"segments":[{"from":"O","to":"A","arrows":"end"},{"from":"O","to":"B","arrows":"end"}]});let params=json!({"diagram":diagram});let r=render("geometry-diagram",&params).unwrap();assert!(r.notes.is_empty());assert!(r.geometry.as_ref().unwrap().warnings.iter().any(|s|s.contains("kink")));let ask=judge_request("copy the supplied source",&r.spec);assert!(ask.contains("IMAGE 1 ONLY")&&ask.contains("not the source or expected givens"));let render=json!({"tool":"render_figure","args":{"id":"geometry-diagram","params":params}}).to_string();let fin=json!({"final":{"id":"geometry-diagram","params":params,"note":"Explicit supplied geometry."}}).to_string();let get=r#"{"tool":"get_figure","args":{"id":"geometry-diagram"}}"#;let mut chat=Script::new(&[get,&render,&fin]);let run=run_with_reference("copy",Some(b"reference"),&mut chat);assert!(run.spec.is_some());assert!(run.note.contains("Geometry checks to resolve"));assert!(chat.seen[2].last().unwrap().text.contains("Authored geometry semantics"));let stored:Json=serde_json::from_str(run.spec.unwrap().params["diagram"].as_str().unwrap()).unwrap();assert_eq!(stored,diagram,"diagnostics must not snap or rewrite authored geometry");
    }

    #[test]
    fn candidate_grid_diagnostics_bind_the_preview_without_entering_the_judge_request() {
        let params=json!({"equations":"","grid_bounds_mode":"Explicit","grid_xmin":0,"grid_xmax":4,"grid_ymin":0,"grid_ymax":4,"xmin":0,"xmax":4.4,"ymin":0,"ymax":4.4,"square":false});
        let get=r#"{"tool":"get_figure","args":{"id":"coordinate-grid"}}"#;
        let draw=json!({"tool":"render_figure","args":{"id":"coordinate-grid","params":params}}).to_string();
        let finish=json!({"final":{"id":"coordinate-grid","params":params,"note":"Source-only supplied grid."}}).to_string();
        let mut chat=Script::new(&[get,&draw,&finish]);
        let run=run_with_reference("copy the printed source",Some(b"reference"),&mut chat);
        let feedback=&chat.seen[2].last().unwrap().text;
        assert!(feedback.contains("coordinate_grid_geometry_v1")&&feedback.contains("not source evidence or a source-match verdict"));
        assert!(feedback.contains(&trace::digest(run.png.as_deref().unwrap())));
        assert!(!judge_request("independent image comparison",run.spec.as_ref().unwrap()).contains("coordinate_grid_geometry_v1"));
        assert!(run.spec.is_some()&&run.error.is_none());
    }

    #[test]
    fn scatter_candidate_diagnostics_bind_tool_preview_and_keep_ordinary_pixels() {
        let params=json!({"axes_mode":"Manual","xmin":0,"xmax":8,"xstep":1,"ymin":0,"ymax":8,"ystep":1,"pts":"0.2,5\n3,2","point_radius":9,"point_outline":false,"fit":false,"eq":false,"rval":false});
        let rendered=render("scatterplot",&params).unwrap();
        let d=find("scatterplot").unwrap();let p=figures::spec::params_from_spec(d,&rendered.spec);
        let ordinary=figures::to_png(&d.svg(&p),1.0).unwrap();
        assert_eq!(rendered.png,flatten_white(&ordinary).unwrap());
        let get=r#"{"tool":"get_figure","args":{"id":"scatterplot"}}"#;
        let draw=json!({"tool":"render_figure","args":{"id":"scatterplot","params":params}}).to_string();
        let finish=json!({"final":{"id":"scatterplot","params":params,"note":"Literal supplied points only."}}).to_string();
        let mut chat=Script::new(&[get,&draw,&finish]);let run=run_with_reference("copy",Some(b"reference"),&mut chat);
        let feedback=&chat.seen[2].last().unwrap().text;
        assert!(feedback.contains("scatter_candidate_diagnostics_v1")&&feedback.contains("not source evidence or a source-match verdict"));
        assert!(feedback.contains(&trace::digest(run.png.as_deref().unwrap())));
        assert!(!judge_request("independent image comparison",run.spec.as_ref().unwrap()).contains("scatter_candidate_diagnostics_v1"));
    }

    #[test]
    fn bad_replies_get_one_correction_then_recover() {
        let (d, _) = numeric_figure();
        let fin = format!(r#"{{"final":{{"id":"{}","params":{{}},"note":"ok"}}}}"#, d.id);
        let mut chat = Script::checked_finals(&["I will draw a graph!", &fin]);
        let run = run("x", &mut chat);
        assert!(run.spec.is_some());
        assert_eq!(run.steps[0].tool, "invalid");
        assert!(chat.seen[1].last().unwrap().text.starts_with("Error:"));
    }

    #[test]
    fn gives_up_after_repeated_garbage() {
        let mut chat = Script::new(&["nope", "still nope", "no json here either", "{}"]);
        let run = run("x", &mut chat);
        assert!(run.spec.is_none());
        assert!(run.error.as_deref().is_some_and(|e| e.contains("invalid replies")), "{:?}", run.error);
    }

    #[test]
    fn unknown_figure_id_is_an_error_the_model_can_read() {
        let mut chat = Script::new(&[r#"{"tool":"get_figure","args":{"id":"nope"}}"#, r#"{"tool":"list_figures"}"#]);
        let run = run("x", &mut chat);
        assert!(run.error.is_some()); // script ran out: the loop was still going, which is the point
        assert!(chat.seen[1].last().unwrap().text.contains("no figure with id"));
    }

    #[test]
    fn turn_limit_keeps_the_last_render() {
        let (d, _) = numeric_figure();
        let render = format!(r#"{{"tool":"render_figure","args":{{"id":"{}"}}}}"#, d.id);
        let replies: Vec<&str> = std::iter::repeat_n(render.as_str(), MAX_STEPS).collect();
        let mut chat = Script::new(&replies);
        let run = run("x", &mut chat);
        assert!(run.error.is_none());
        assert!(run.spec.is_some());
        assert!(run.note.contains("turn limit"));
    }

    #[test]
    fn model_failure_surfaces_cleanly() {
        let mut chat = Script::new(&[]);
        let run = run("x", &mut chat);
        assert!(run.error.as_deref().is_some_and(|e| e.contains("model call failed")));
    }

    #[test]
    fn a_clamped_final_is_flagged_in_the_note_even_if_the_model_said_nothing() {
        let (d, p) = numeric_figure();
        let Kind::Float { max, .. } = p.kind else { unreachable!() };
        let fin = format!(r#"{{"final":{{"id":"{}","params":{{"{}":{}}},"note":""}}}}"#, d.id, p.key, max + 500.0);
        let run = run("x", &mut Script::checked_finals(&[&fin, &fin]));
        assert!(run.note.starts_with("Adjusted:") && run.note.contains(p.key), "{:?}", run.note);
        let said = format!(r#"{{"final":{{"id":"{}","params":{{"{}":{}}},"note":"Used the limit."}}}}"#, d.id, p.key, max + 500.0);
        let run = super::run("x", &mut Script::checked_finals(&[&said]));
        assert!(run.note.starts_with("Used the limit. Adjusted:"), "{:?}", run.note);
    }

    #[test]
    fn an_empty_final_note_is_asked_for_once_and_then_accepted() {
        let (d, _) = numeric_figure();
        let empty = format!(r#"{{"final":{{"id":"{}","params":{{}},"note":""}}}}"#, d.id);
        let noted = format!(r#"{{"final":{{"id":"{}","params":{{}},"note":"Made it."}}}}"#, d.id);
        let mut chat = Script::checked_finals(&[&empty, &noted]);
        let r = run("x", &mut chat);
        assert_eq!(r.note, "Made it.");
        assert!(chat.seen.iter().any(|turns| turns.last().unwrap().text.contains("empty note")));
        // A model that stays silent after being asked still gets its figure.
        let r = super::run("x", &mut Script::checked_finals(&[&empty, &empty]));
        assert!(r.spec.is_some() && r.note.is_empty());
    }

    #[test]
    fn a_note_beside_final_counts_as_the_note() {
        let (d, _) = numeric_figure();
        let beside = format!(r#"{{"final":{{"id":"{}","params":{{}}}},"note":"Made it."}}"#, d.id);
        let mut chat = Script::checked_finals(&[&beside]);
        let r = run("x", &mut chat);
        assert_eq!(r.note, "Made it.");
        assert_eq!(chat.seen.len(), 3, "schema, preview and final; no extra note turn");
    }

    #[test]
    fn a_reply_with_no_command_gets_a_specific_correction() {
        let (d, _) = numeric_figure();
        let fin = format!(r#"{{"final":{{"id":"{}","params":{{}},"note":"ok"}}}}"#, d.id);
        let mut chat = Script::checked_finals(&[r#"{"sees":"a thing"}"#, &fin]);
        let run = run("x", &mut chat);
        assert!(run.spec.is_some());
        assert!(chat.seen[1].last().unwrap().text.contains("no \"tool\""));
    }

    #[test]
    fn a_second_object_after_the_first_is_ignored() {
        let v = parse_reply(r#"{"tool":"get_figure","args":{"id":"triangle"}} {"final":{"id":"x"}}"#).unwrap();
        assert_eq!(v["tool"], "get_figure");
        assert!(parse_reply("{broken").is_err());
    }

    #[test]
    fn fenced_replies_parse() {
        let v = parse_reply("```json\n{\"tool\":\"list_figures\"}\n```").unwrap();
        assert_eq!(v["tool"], "list_figures");
    }

    // ---------- retries ----------

    /// Answers the queued verdicts in order; `None` entries are a reviewer that cannot be reached.
    struct Reviewer {
        verdicts: Vec<Option<(bool, &'static str)>>,
        asked: usize,
    }

    impl Judge for Reviewer {
        fn judge(&mut self, _: &str, _: &[u8], _: Option<&[u8]>) -> Result<Verdict, String> {
            self.asked += 1;
            match self.verdicts.remove(0) {
                Some((matches, why)) => Ok(Verdict { matches, problems: if why.is_empty() { vec![] } else { vec![why.to_string()] } }),
                None => Err("unreachable".into()),
            }
        }
    }

    const PIC: &[u8] = b"reference";

    fn final_for(id: &str, params: &str) -> String {
        format!(r#"{{"final":{{"id":"{id}","params":{params},"note":"ok"}}}}"#)
    }

    /// Two different figures to tell attempts apart.
    fn two_figures() -> (String, String) {
        let mut it = registry().iter();
        (it.next().unwrap().id.to_string(), it.next().unwrap().id.to_string())
    }

    fn write_trace_fixture(name:&str,run:&mut AgentRun) {
        if let Ok(dir)=std::env::var("VERSHION_TRACE_FIXTURES_OUT") {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(std::path::Path::new(&dir).join(format!("{name}.json")),serde_json::to_vec_pretty(&run.take_execution_trace()).unwrap()).unwrap();
        }
    }

    #[test]
    fn a_reviewed_mismatch_is_tried_again_and_told_what_went_wrong() {
        let (a, b) = two_figures();
        let mut chat = Script::checked_finals(&[&final_for(&a, "{}"), &final_for(&b, "{}")]);
        let mut rev = Reviewer { verdicts: vec![Some((false, "drew four atoms, the picture has three")), Some((true, ""))], asked: 0 };
        let r = run_with_retries("copy it", Some(PIC), &mut chat, Some(&mut rev), 3);
        assert_eq!(r.tries, 2);
        assert_eq!(r.selected_attempt,2);assert_eq!(r.attempts.len(),2);
        assert!(r.attempts[0].review.as_ref().is_some_and(|v|!v.matches));assert!(r.attempts[1].review.as_ref().is_some_and(|v|v.matches));
        assert_eq!(r.attempts[1].png_sha256.as_deref(),r.png.as_deref().map(trace::digest).as_deref());
        for attempt in &r.attempts {assert!(attempt.turns.iter().all(|t|t.turn<=t.limit&&t.limit<=MAX_STEPS+GENERIC_RECOVERY_STEPS));assert!(attempt.turns[0].appended_messages[1].image_sha256.contains(&trace::digest(PIC)));}
        assert!(r.attempts[0].turns.iter().flat_map(|t|&t.appended_messages).any(|m|m.text.contains("Parameters")||m.text.contains("params")),"actual schema and tool feedback are preserved");
        assert_eq!(r.spec.as_ref().map(|s| s.id.as_str()), Some(b.as_str()));
        assert!(r.review.as_ref().is_some_and(|v| v.matches));
        let second = &chat.seen[3][1].text;
        assert!(second.starts_with("Request: copy it"), "{second}");
        assert!(second.contains("Attempt 1: drew") && second.contains(&a) && second.contains("drew four atoms"), "{second}");
    }

    #[test]
    fn uncertain_source_topology_stops_before_any_maker_or_judge_request() {
        unsafe { std::env::set_var("VERSHION_STORE_DIR",std::env::temp_dir().join(format!("vershion-source-topology-hold-tests-{}",std::process::id()))); }
        let facts=json!({"plot":null,"focus_box_xyxy_1000":null,"structure":"Faint structural strokes.","labels":[],"marks":[],"connections":[],"uncertain":["The endpoint is too faint to distinguish a crossing from a join."],"topology":{"status":"uncertain","reason":"The endpoint is too faint to distinguish a crossing from a join.","nodes":[],"edges":[],"crossings":[]}});
        let reply=(200,json!({"choices":[{"message":{"content":facts.to_string()}}]}).to_string());
        // Two readings of two calls each: the first ends uncertain, one fresh reading follows.
        let(base,server)=crate::ai::tests::stub_relay_heads(vec![reply.clone(),reply.clone(),reply.clone(),reply]);
        let cfg=AiCfg{provider:"custom".into(),base,native_tools:true,..AiCfg::default()};
        let mut source=Vec::new();image::DynamicImage::ImageRgb8(image::RgbImage::new(16,16)).write_to(&mut std::io::Cursor::new(&mut source),image::ImageFormat::Png).unwrap();
        let run=crate::ai::block_on(run_model_async("Copy these source strokes.",Some(&source),&cfg));
        assert!(run.error.as_deref().unwrap().contains("crossing from a join"),"{:?}",run.error);
        let seen=server.join().unwrap();
        assert_eq!(seen.len(),4,"Two bounded readings (reading plus reinspection each), then the figure is held; no maker or judge.");
        assert!(seen.iter().all(|(head,_)|crate::ai::tests::sent_step(head).as_deref()==Some("observe")),"source readings are the observe step");
        let first=run.first_observation.as_ref().expect("the first uncertain reading is kept");
        assert_eq!(first.error_stage,Some(crate::ai::figure_observation::ObservationErrorStage::UncertainSource));
        assert!(run.spec.is_none()&&run.png.is_none()&&run.attempts.is_empty()&&run.steps.is_empty());
        let observation=run.observation.unwrap();
        assert_eq!(observation.facts,Some(facts));
        assert_eq!(observation.replies.len(),2);
        assert_eq!(observation.error_stage,Some(crate::ai::figure_observation::ObservationErrorStage::UncertainSource));
        assert!(observation.error.is_some());
    }

    #[test]
    fn source_only_guidance_reaches_the_maker_but_not_the_reviewer() {
        struct ReviewWithoutEvidence;
        impl Judge for ReviewWithoutEvidence {fn judge(&mut self,request:&str,_:&[u8],_:Option<&[u8]>)->Result<Verdict,String>{assert!(!request.contains("PRIVATE_SOURCE_READ"));Ok(Verdict{matches:true,problems:Vec::new()})}}
        let(a,_)=two_figures();let mut chat=Script::checked_finals(&[&final_for(&a,"{}")]);let mut judge=ReviewWithoutEvidence;
        let mut run=crate::ai::block_on(run_with_retries_context_async("copy",Some(PIC),&mut BlockingChat(&mut chat),Some(&mut BlockingJudge(&mut judge)),3,Some("PRIVATE_SOURCE_READ"),None,&CheapContext::default()));
        assert!(run.review.as_ref().unwrap().matches);assert!(chat.seen[0][1].text.contains("PRIVATE_SOURCE_READ"));
        let execution=run.take_execution_trace();assert_eq!(execution.selected_attempt,1);assert_eq!(execution.attempts.len(),1);assert!(run.attempts.is_empty());
    }

    #[test]
    fn it_stops_after_three_tries_and_keeps_the_last_figure() {
        let (a, b) = two_figures();
        let c = registry().iter().nth(2).unwrap().id.to_string();
        let mut chat = Script::checked_finals(&[&final_for(&a, "{}"), &final_for(&b, "{}"), &final_for(&c, "{}")]);
        let mut rev = Reviewer { verdicts: vec![Some((false, "x")), Some((false, "y")), Some((false, "z"))], asked: 0 };
        let r = run_with_retries("r", Some(PIC), &mut chat, Some(&mut rev), MAX_TRIES);
        assert_eq!((r.tries, rev.asked), (3, 3));
        assert_eq!(r.spec.as_ref().map(|s| s.id.as_str()), Some(c.as_str()));
        assert!(r.review.as_ref().is_some_and(|v| !v.matches));
    }

    #[test]
    fn few_tries_flag_lowers_the_attempt_and_turn_caps() {
        // Off is today's budget exactly; on is two attempts of five turns each.
        assert_eq!(AgentBudget::for_flag(false),AgentBudget{tries:MAX_TRIES,steps:MAX_STEPS,recovery:GENERIC_RECOVERY_STEPS});
        assert_eq!(AgentBudget::for_flag(true),AgentBudget{tries:2,steps:5,recovery:GENERIC_RECOVERY_STEPS});
        let(few,default)=(AgentBudget::FEW,AgentBudget::DEFAULT);
        assert!(few.tries<default.tries&&few.steps<default.steps&&few.cap()<default.cap());
        // The default budget sends exactly today's system prompt; the smaller one states its own count.
        for reference in [false,true] {for native in [false,true] {
            assert_eq!(system_prompt_steps(reference,native,default.steps),system_prompt(reference,native));
        }}
        assert!(system_prompt_steps(true,false,few.steps).contains("The normal budget is 5 turns;"));
        // Each attempt stops at its own turn cap and keeps the last render as the turn-limit fallback.
        let get=r#"{"tool":"get_figure","args":{"id":"coordinate-grid"}}"#;
        let draw=r#"{"tool":"render_figure","args":{"id":"coordinate-grid","params":{}}}"#;
        for budget in [few,default] {
            let mut commands=vec![get,draw];commands.extend(std::iter::repeat_n(get,budget.steps));
            let mut chat=Script::new(&commands);
            let run=crate::ai::block_on(run_with_reference_budget_async("Draw.",Some(PIC),&mut BlockingChat(&mut chat),None,budget,&CheapContext::default()));
            assert_eq!(chat.seen.len(),budget.steps);
            assert!(run.note.contains("turn limit")&&run.spec.is_some()&&run.error.is_none());
            assert!(run.turns.iter().all(|t|t.limit<=budget.cap()));
        }
        // With nothing rendered the capped attempt fails as before (the import keeps the crop).
        let mut chat=Script::new(&vec![get;MAX_STEPS+GENERIC_RECOVERY_STEPS]);
        let run=crate::ai::block_on(run_with_reference_budget_async("Draw.",Some(PIC),&mut BlockingChat(&mut chat),None,few,&CheapContext::default()));
        assert_eq!(chat.seen.len(),FEW_TRIES_MAX_STEPS);
        assert!(run.spec.is_none()&&run.error.as_deref().unwrap().contains("used all its turns"));
        // Two attempts: the first render plus one repair told what the reviewer saw, then it stops.
        let (a, b) = two_figures();
        let c = registry().iter().nth(2).unwrap().id.to_string();
        let mut chat = Script::checked_finals(&[&final_for(&a, "{}"), &final_for(&b, "{}"), &final_for(&c, "{}")]);
        let mut rev = Reviewer { verdicts: vec![Some((false, "x")), Some((false, "y")), Some((false, "z"))], asked: 0 };
        let r = run_with_retries("r", Some(PIC), &mut chat, Some(&mut rev), few.tries);
        assert_eq!((r.tries, rev.asked), (2, 2));
        assert_eq!(r.spec.as_ref().map(|s| s.id.as_str()), Some(b.as_str()));
        assert!(chat.seen.last().unwrap()[1].text.contains("a reviewer comparing it with the reference said: x"));
    }

    #[test]
    fn tolerant_json_flag_reads_wrapped_judge_verdicts_and_off_keeps_todays_parse() {
        let verdict=r#"{"matches":false,"problems":["label {A} is missing }","extra \"{\" glyph"]}"#;
        // Prose with a brace before the verdict defeats today's first-brace read; tolerant reads it.
        for raw in [format!("I compared {{the two images}} closely.\n```json\n{verdict}\n```"),format!("Checked {{A}} first. {verdict}")] {
            assert!(ModelJudge::parse_verdict_with(raw.clone(),false).is_err(),"{raw}");
            let v=ModelJudge::parse_verdict_with(raw,true).unwrap();
            assert!(!v.matches);assert_eq!(v.problems,vec!["label {A} is missing }".to_string(),"extra \"{\" glyph".to_string()]);
        }
        // What today already reads (a fence, prose after) reads the same either way.
        for raw in [format!("```json\n{verdict}\n```"),format!("{verdict} That is all.")] {
            for tolerant in [false,true] {assert_eq!(ModelJudge::parse_verdict_with(raw.clone(),tolerant).unwrap().problems.len(),2);}
        }
        for tolerant in [false,true] {
            assert!(ModelJudge::parse_verdict_with("a malformed reviewer reply".into(),tolerant).is_err());
            assert!(ModelJudge::parse_verdict_with(r#"{"problems":[]}"#.into(),tolerant).unwrap_err().contains("no matches field"));
        }
    }

    #[test]
    fn type_in_code_preload_lets_the_first_turn_render_and_off_is_todays_discovery() {
        let draw=r#"{"tool":"render_figure","args":{"id":"motion-graphs","params":{}}}"#;
        let fin=r#"{"final":{"id":"motion-graphs","params":{},"note":"Position-time graph."}}"#;
        let schema=tool_get_context(&json!({"id":"motion-graphs"}),true).unwrap();
        // Off: the first turn is today's and the agent must fetch the schema before its first render.
        let mut chat=Script::new(&[draw,draw,fin]);
        let run=crate::ai::block_on(run_with_reference_budget_async("Draw.",Some(PIC),&mut BlockingChat(&mut chat),None,AgentBudget::DEFAULT,&CheapContext::default()));
        assert_eq!(chat.seen[0][1].text,"Request: Draw.");
        assert_eq!(run.steps.iter().map(|s|s.tool.as_str()).collect::<Vec<_>>(),["get_figure","render_figure","final"]);
        assert_eq!(chat.seen.len(),3);
        // On: the schema arrives in the first turn, so the first reply renders and two turns finish.
        let cheap=CheapContext{preload:vec!["motion-graphs"],labels:None,..CheapContext::default()};
        let mut chat=Script::new(&[draw,fin]);
        let run=crate::ai::block_on(run_with_reference_budget_async("Draw.",Some(PIC),&mut BlockingChat(&mut chat),None,AgentBudget::DEFAULT,&cheap));
        assert!(run.error.is_none()&&run.spec.as_ref().is_some_and(|s|s.id=="motion-graphs"),"{:?}",run.error);
        assert_eq!(run.steps.iter().map(|s|s.tool.as_str()).collect::<Vec<_>>(),["preload_figures","render_figure","final"]);
        assert_eq!(chat.seen.len(),2);
        let first=&chat.seen[0][1];
        assert!(first.text.starts_with("Request: Draw.")&&first.text.contains(&schema)&&first.images==vec![PIC.to_vec()]);
        assert_eq!(chat.seen[0][0].text,system_prompt(true,false),"the system prompt is unchanged");
        // Discovery and declining stay available: another generator still gets its own schema.
        let other=r#"{"tool":"render_figure","args":{"id":"geometry-diagram","params":{}}}"#;
        let mut chat=Script::new(&[r#"{"tool":"list_figures","args":{}}"#,other,other,r#"{"final":{"id":"geometry-diagram","params":{},"note":"Explicit drawing."}}"#]);
        let run=crate::ai::block_on(run_with_reference_budget_async("Draw.",Some(PIC),&mut BlockingChat(&mut chat),None,AgentBudget::DEFAULT,&cheap));
        assert_eq!(run.steps.iter().map(|s|s.tool.as_str()).collect::<Vec<_>>(),["preload_figures","list_figures","get_figure","render_figure","final"]);
        let mut chat=Script::new(&[r#"{"cannot":"No listed generator fits."}"#,r#"{"cannot":"Still no fit."}"#]);
        let run=crate::ai::block_on(run_with_reference_budget_async("Draw.",Some(PIC),&mut BlockingChat(&mut chat),None,AgentBudget::DEFAULT,&cheap));
        assert!(run.declined.is_some());
    }

    struct CapturingJudge{requests:Vec<String>}
    impl Judge for CapturingJudge{fn judge(&mut self,request:&str,_:&[u8],_:Option<&[u8]>)->Result<Verdict,String>{self.requests.push(request.to_string());Ok(Verdict{matches:true,problems:vec![]})}}

    #[test]
    fn label_check_sends_one_repair_turn_before_review_and_off_never_does(){
        let params=json!({"diagram":{"nodes":{"A":[30,30],"B":[170,130]},"segments":[{"from":"A","to":"B"}],"labels":[{"at":[100,80],"text":"10.0 cm"}]}});
        let get=r#"{"tool":"get_figure","args":{"id":"geometry-diagram"}}"#;
        let draw=json!({"tool":"render_figure","args":{"id":"geometry-diagram","params":params}}).to_string();
        let fin=json!({"final":{"id":"geometry-diagram","params":params,"note":"Copied the segment."}}).to_string();
        assert!(spec_texts(&render("geometry-diagram",&params).unwrap().spec).contains(&"10.0 cm".to_string()));
        let run_with=|replies:&[&str],cheap:&CheapContext|{
            let mut chat=Script::new(replies);let mut judge=CapturingJudge{requests:vec![]};
            let run=crate::ai::block_on(run_with_retries_context_async("copy",Some(PIC),&mut BlockingChat(&mut chat),Some(&mut BlockingJudge(&mut judge)),1,None,None,cheap));
            (run,chat,judge.requests)
        };
        // Off: no check, no repair turn, and the judge gets today's request.
        let (run,chat,asked)=run_with(&[get,&draw,&fin],&CheapContext::default());
        assert!(run.spec.is_some()&&!run.steps.iter().any(|s|s.tool=="label_check"));
        assert_eq!(chat.seen.len(),3);
        assert_eq!(asked,vec![judge_request("copy",run.spec.as_ref().unwrap())]);
        // On with recorded labels the figure lacks: one repair turn naming them, then the same final is accepted.
        // The comparison is literal: "10 cm" is not the drawn "10.0 cm".
        let cheap=CheapContext{preload:vec![],labels:Some(vec!["10.0 cm".into(),"10 cm".into(),"Bedrock".into()]),..CheapContext::default()};
        let (run,chat,asked)=run_with(&[get,&draw,&fin,&fin],&cheap);
        assert!(run.spec.is_some()&&run.error.is_none(),"{:?}",run.error);
        assert_eq!(run.steps.iter().map(|s|s.tool.as_str()).collect::<Vec<_>>(),["get_figure","render_figure","label_check","final"]);
        let repair=&chat.seen[3].last().unwrap().text;
        assert!(repair.contains("\"Bedrock\"")&&repair.contains("\"10 cm\"")&&!repair.contains("\"10.0 cm\""),"{repair}");
        assert_eq!(asked.len(),1);
        assert!(asked[0].starts_with(&judge_request("copy",run.spec.as_ref().unwrap())));
        assert!(asked[0].contains("Found: \"10.0 cm\".")&&asked[0].contains("Not found: \"10 cm\", \"Bedrock\".")&&asked[0].contains("question text")&&asked[0].contains("still a mismatch"));
        // On with every label drawn: no repair turn, and the judge is told what the lookup found.
        let cheap=CheapContext{preload:vec![],labels:Some(vec!["10.0 cm".into()]),..CheapContext::default()};
        let (run,chat,asked)=run_with(&[get,&draw,&fin],&cheap);
        assert!(run.spec.is_some()&&!run.steps.iter().any(|s|s.tool=="label_check"));
        assert_eq!(chat.seen.len(),3);
        assert!(asked[0].contains("Found: \"10.0 cm\".")&&!asked[0].contains("Not found"));
        // No turn left for a repair: the final is accepted as before and the judge hears what is missing.
        let cheap=CheapContext{preload:vec![],labels:Some(vec!["Bedrock".into()]),..CheapContext::default()};
        let mut replies=vec![get;MAX_STEPS-2];replies.extend([draw.as_str(),fin.as_str()]);
        let (run,_,asked)=run_with(&replies,&cheap);
        assert!(run.spec.is_some()&&!run.steps.iter().any(|s|s.tool=="label_check"));
        assert!(asked[0].contains("Not found: \"Bedrock\"."));
    }

    #[test]
    fn a_model_that_redraws_the_same_figure_is_not_asked_again() {
        let (a, _) = two_figures();
        let mut chat = Script::checked_finals(&[&final_for(&a, "{}"), &final_for(&a, "{}"), &final_for(&a, "{}")]);
        let mut rev = Reviewer { verdicts: vec![Some((false, "x")), Some((false, "x")), Some((false, "x"))], asked: 0 };
        let r = run_with_retries("r", Some(PIC), &mut chat, Some(&mut rev), 3);
        assert_eq!(r.tries, 2, "the second identical figure ends it");
    }

    #[test]
    fn a_decline_an_unreachable_reviewer_and_a_text_request_never_retry() {
        let (a, _) = two_figures();
        let r = run_with_retries("r", Some(PIC), &mut Script::checked_finals(&[r#"{"cannot":"no generator"}"#,r#"{"cannot":"generic primitives cannot represent this source"}"#]), None, 3);
        assert!(r.declined.is_some() && r.tries == 1);
        let mut rev = Reviewer { verdicts: vec![None], asked: 0 };
        let r = run_with_retries("r", Some(PIC), &mut Script::checked_finals(&[&final_for(&a, "{}")]), Some(&mut rev), 3);
        assert!(r.spec.is_some() && r.tries == 1 && r.review.is_none());
        // Without a reference there is nothing to compare against, so the reviewer is not asked.
        let mut rev = Reviewer { verdicts: vec![Some((false, "x"))], asked: 0 };
        let r = run_with_retries("r", None, &mut Script::checked_finals(&[&final_for(&a, "{}")]), Some(&mut rev), 3);
        assert!(r.spec.is_some() && rev.asked == 0);
    }

    #[test]
    fn a_failed_attempt_is_tried_again_and_an_all_failed_run_reports_the_last_error() {
        let (a, _) = two_figures();
        let mut chat = Script::checked_finals(&["junk", "junk", "junk", &final_for(&a, "{}")]);
        let mut rev = Reviewer { verdicts: vec![Some((true, ""))], asked: 0 };
        let r = run_with_retries("r", Some(PIC), &mut chat, Some(&mut rev), 3);
        assert!(r.spec.is_some() && r.tries == 2);
        assert!(chat.seen[3][1].text.contains("no figure"), "{}", chat.seen[3][1].text);
        let r = run_with_retries("r", Some(PIC), &mut Script::checked_finals(&["junk"; 9]), None, 3);
        assert!(r.spec.is_none() && r.error.is_some());
    }

    #[test]
    fn trace_keeps_earlier_selected_figure_after_later_nofigure_attempts() {
        let(a,_)=two_figures();
        let mut chat=Script::checked_finals(&[&final_for(&a,"{}"),"junk","junk","junk","junk","junk","junk"]);
        let mut judge=Reviewer{verdicts:vec![Some((false,"wrong source labels"))],asked:0};
        let mut run=run_with_retries("copy",Some(PIC),&mut chat,Some(&mut judge),3);
        assert_eq!((run.tries,run.selected_attempt,run.attempts.len()),(3,1,3));
        assert_eq!(run.spec.as_ref().unwrap().id,a);
        assert!(run.attempts[0].review.as_ref().is_some_and(|v|!v.matches));
        assert_eq!(run.attempts[0].png_sha256,run.png.as_deref().map(trace::digest));
        for attempt in &run.attempts[1..] {assert!(attempt.spec.is_none()&&attempt.error.is_some());assert_eq!(attempt.turns.len(),3);}
        write_trace_fixture("earlier-fallback",&mut run);
    }

    #[test]
    fn trace_accounts_for_decline_and_all_failed_attempts() {
        let mut run=run_with_retries("copy",Some(PIC),&mut Script::new(&[r#"{"cannot":"unreadable"}"#,r#"{"cannot":"no supported reconstruction"}"#]),None,3);
        assert_eq!((run.selected_attempt,run.attempts.len()),(1,1));
        assert_eq!(run.attempts[0].declined.as_deref(),Some("no supported reconstruction"));
        assert_eq!(run.attempts[0].turns.len(),2);
        write_trace_fixture("declined",&mut run);
        let mut run=run_with_retries("copy",Some(PIC),&mut Script::new(&["junk";9]),None,3);
        assert_eq!((run.selected_attempt,run.attempts.len()),(3,3));
        assert!(run.attempts.iter().all(|a|a.spec.is_none()&&a.error.is_some()&&a.turns.len()==3));
        write_trace_fixture("all-nofigure",&mut run);
    }

    #[test]
    fn arrowhead_style_is_strict_only_where_the_figure_can_draw_both() {
        let spec=|id:&str|FigureSpec{id:id.into(),params:Default::default()};
        assert!(selectable_arrowheads("coordinate-grid"),"the grid offers Triangle and Line arrows");
        assert!(judge_request("copy",&spec("coordinate-grid")).contains("ARROWHEAD STYLE IS SELECTABLE"));
        assert!(judge_request("copy",&spec("coordinate-grid")).contains("even when its back edge is swept back, notched or barbed"),"a notched filled head is a Triangle arrow");
        assert!(!selectable_arrowheads("geometry-diagram"),"geometry arrows have one style");
        assert!(!judge_request("copy",&spec("geometry-diagram")).contains("ARROWHEAD STYLE IS SELECTABLE"));
    }
    #[test]
    fn maker_turns_and_the_judge_label_their_own_steps() {
        let call=json!({"id":"one","type":"function","function":{"name":"get_figure","arguments":"{\"id\":\"coordinate-grid\"}"}});
        let turn=(200,json!({"choices":[{"finish_reason":"tool_calls","message":{"content":null,"tool_calls":[call]}}]}).to_string());
        let verdict=(200,json!({"choices":[{"finish_reason":"stop","message":{"content":"{\"matches\":true,\"problems\":[]}"}}]}).to_string());
        let(base,server)=crate::ai::tests::stub_relay_heads(vec![turn,verdict]);
        // The caller's own configuration is not labelled; each stage labels its requests.
        let cfg=AiCfg{provider:"custom".into(),base,native_tools:true,..AiCfg::default()};
        crate::ai::block_on(ModelChat::new(&cfg).chat_async(&[Turn::new("user","copy")])).unwrap();
        crate::ai::block_on(ModelJudge::new(&cfg).judge_async("copy",PIC,None)).unwrap();
        assert_eq!(cfg.step,None);
        let steps:Vec<_>=server.join().unwrap().iter().map(|(head,_)|crate::ai::tests::sent_step(head)).collect();
        assert_eq!(steps,vec![Some("agent".to_string()),Some("judge".to_string())]);
    }
    #[test]
    fn trace_records_judge_input_order_raw_reply_and_parse_failure() {
        unsafe { std::env::set_var("VERSHION_STORE_DIR",std::env::temp_dir().join(format!("vershion-judge-trace-tests-{}",std::process::id()))); }
        let bad_reply="a malformed reviewer reply";
        let(base,server)=crate::ai::tests::stub_relay(vec![(200,json!({"choices":[{"message":{"content":bad_reply},"finish_reason":"stop"}]}).to_string())]);
        let cfg=AiCfg{provider:"custom".into(),base,..AiCfg::default()};
        let mut judge=ModelJudge::new(&cfg);
        let(a,_)=two_figures();
        let mut chat=Script::checked_finals(&[&final_for(&a,"{}")]);
        let mut run=run_with_retries("copy exact source",Some(PIC),&mut chat,Some(&mut judge),3);
        assert_eq!((run.tries,run.attempts.len()),(1,1),"review failures still stop without approval");
        assert!(run.review.is_none());
        let attempt=&run.attempts[0];
        assert!(attempt.judge_error.is_some());
        let trace=attempt.judge_turn.as_ref().unwrap();
        assert_eq!((trace.turn,trace.limit),(1,1));
        assert_eq!(trace.reply.as_deref(),Some(bad_reply));
        assert_eq!(trace.error,attempt.judge_error);
        assert_eq!(trace.provider_reply.as_ref().unwrap()["choice"]["message"]["content"],bad_reply);
        let input=&trace.appended_messages[0];
        assert_eq!(input.image_sha256,vec![run.png.as_deref().map(trace::digest).unwrap(),trace::digest(PIC)]);
        assert!(trace.image_derivations.is_empty());
        assert!(trace.image_detail_error.is_some(),"invalid fixture image falls back to full pair without invented detail pixels");
        let sent=server.join().unwrap();let body:Json=serde_json::from_str(&sent[0].1).unwrap();
        assert_eq!(body["messages"][0]["content"][0]["text"],input.text,"persist exact reviewer prompt");
        assert!(input.text.contains("Image 1")&&input.text.contains("Image 2"));
        assert!(input.text.contains("not pixel-identical typography")&&input.text.contains("Missing arrows"));
        assert!(input.text.contains("a value the source scale already fixes")&&input.text.contains("Any other added number"),"only an added end scale label is excused");
        assert!(input.text.contains("Unless the request states that arrowhead style is selectable")&&input.text.contains("missing, extra or reversed arrowhead remains a mismatch"),"arrowhead style is cosmetic, presence is not");
        assert!(input.text.contains("same angle sector")&&input.text.contains("A label moved into a different sector"),"small shifts are cosmetic, sector and join changes are not");
        assert!(input.text.contains("extra surrounding context that the crop does not show")&&input.text.contains("an added title, caption, text, value, answer")&&input.text.contains("missing subdivision ticks, remains a mismatch"),"style and context are cosmetic; additions of content and scale changes are not");
        assert!(input.text.contains("confirm it is dashed or dotted there too")&&input.text.contains("a reversed arrow or chevron is a mismatch"),"hidden-edge style and arrow direction are checked edge by edge");
        assert!(input.text.contains(PROVIDED_FIELD_BORDERS));
        write_trace_fixture("judge-parse-failure",&mut run);
    }

    // ---------- CHEAPIMPORT_CLIP_CHECK ----------

    /// A free-body diagram whose "30 N" label runs past the right edge (without the generator's
    /// own clip fix, which reads the process flag that tests leave unset).
    fn clipped_fbd() -> Json { json!({"n":2,"f1_ang":0,"f2_ang":180,"f1_lab":"30 N","f2_lab":"12 N"}) }

    fn clip_run(replies:&[String],cheap:&CheapContext)->(AgentRun,Script,Vec<String>){
        let mut chat=Script::new(&replies.iter().map(String::as_str).collect::<Vec<_>>());let mut judge=CapturingJudge{requests:vec![]};
        let run=crate::ai::block_on(run_with_retries_context_async("copy",Some(PIC),&mut BlockingChat(&mut chat),Some(&mut BlockingJudge(&mut judge)),1,None,None,cheap));
        (run,chat,judge.requests)
    }
    fn clip_on()->CheapContext{CheapContext::default().with_clip_check(true)}
    fn cmd_render(id:&str,params:&Json)->String{json!({"tool":"render_figure","args":{"id":id,"params":params}}).to_string()}
    fn cmd_final(id:&str,params:&Json)->String{json!({"final":{"id":id,"params":params,"note":"Copied it."}}).to_string()}
    fn cmd_get(id:&str)->String{json!({"tool":"get_figure","args":{"id":id}}).to_string()}

    #[test]
    fn clip_check_off_leaves_a_cut_figure_and_every_request_unchanged(){
        let fbd=clipped_fbd();
        assert!(figures::clip::find(&render("free-body-diagram",&fbd).unwrap().svg).unwrap().is_clipped(),"the fixture must cut ink");
        let replies=[cmd_get("free-body-diagram"),cmd_render("free-body-diagram",&fbd),cmd_final("free-body-diagram",&fbd)];
        let (run,chat,asked)=clip_run(&replies,&CheapContext::default());
        assert!(run.spec.is_some()&&run.error.is_none());
        assert_eq!(asked.len(),1,"the judge sees it, as today");
        assert!(run.steps.iter().all(|s|s.tool!="clip_check"));
        assert!(chat.seen.iter().flatten().all(|t|!t.text.contains("Canvas check")&&!t.text.contains("canvas edge")));
        // The render reply is today's text exactly.
        let r=render_context("free-body-diagram",&fbd,true).unwrap();
        assert_eq!(chat.seen[2].last().unwrap().text,format!("{}\n(6 turns left)",render_feedback_with_contract("free-body-diagram",&r,None)));
        assert_eq!(CheapContext::default().clip_check,false);
    }

    #[test]
    fn clip_check_names_cut_items_gives_a_repair_turn_and_never_judges_a_cut_final(){
        let fbd=clipped_fbd();
        let fixed=json!({"n":2,"f1_ang":90,"f2_ang":270,"f1_lab":"30 N","f2_lab":"12 N"});
        assert!(!figures::clip::find(&render("free-body-diagram",&fixed).unwrap().svg).unwrap().is_clipped());
        let replies=[cmd_get("free-body-diagram"),cmd_render("free-body-diagram",&fbd),cmd_final("free-body-diagram",&fbd),cmd_render("free-body-diagram",&fixed),cmd_final("free-body-diagram",&fixed)];
        let (run,chat,asked)=clip_run(&replies,&clip_on());
        assert!(run.error.is_none(),"{:?}",run.error);
        assert_eq!(run.spec.as_ref().unwrap().params["f1_ang"],json!(90.0));
        assert_eq!(asked.len(),1,"only the whole figure is judged");
        let render_reply=&chat.seen[2].last().unwrap().text;
        assert!(render_reply.contains("Canvas check: this render cuts drawn ink off at the canvas edge")&&render_reply.contains("- text '30 N' extends ")&&render_reply.contains(" px past the right edge"),"{render_reply}");
        let repair=&chat.seen[3].last().unwrap().text;
        assert!(repair.starts_with("Not finished: the final figure cuts drawn ink off at the canvas edge")&&repair.contains("text '30 N' extends ")&&repair.contains("Never drop, shorten or change a printed value or label"),"{repair}");
        assert_eq!(run.steps.iter().map(|s|s.tool.as_str()).collect::<Vec<_>>(),["get_figure","render_figure","clip_check","render_figure","final"]);
        // A cut final with no turn left fails: the crop is kept and the judge is never asked.
        // The final on the last normal turn takes the two reserved turns for repairs, then fails.
        let mut replies=vec![cmd_get("free-body-diagram");MAX_STEPS-2];
        replies.extend([cmd_render("free-body-diagram",&fbd),cmd_final("free-body-diagram",&fbd),cmd_final("free-body-diagram",&fbd),cmd_final("free-body-diagram",&fbd)]);
        let (run,_,asked)=clip_run(&replies,&clip_on());
        assert!(run.spec.is_none()&&asked.is_empty(),"{:?}",run.spec);
        assert!(run.error.as_deref().unwrap_or("").contains("cut drawn ink off at the canvas edge and no turn was left"),"{:?}",run.error);
        // A cut last render kept at the turn limit is not kept either.
        let mut replies=vec![cmd_get("free-body-diagram")];replies.extend(vec![cmd_render("free-body-diagram",&fbd);MAX_STEPS-1]);
        let (run,_,asked)=clip_run(&replies,&clip_on());
        assert!(run.spec.is_none()&&asked.is_empty());
        assert!(run.error.as_deref().unwrap_or("").starts_with("Stopped at the turn limit, and the figure cut drawn ink"),"{:?}",run.error);
        // Off, the same turn-limit run keeps the cut render, as today.
        let (run,_,asked)=clip_run(&replies,&CheapContext::default());
        assert!(run.spec.is_some()&&asked.len()==1);
    }

    #[test]
    fn clip_check_refits_a_geometry_canvas_without_changing_the_drawing(){
        // Nodes past the left and top edges of the default 390 x 285 canvas.
        let params=json!({"diagram":{"nodes":{"A":[-8,40],"B":[200,-6],"C":[300,200]},"segments":[{"from":"A","to":"B"},{"from":"B","to":"C"}],"labels":[{"at":[120,120],"text":"Nozzle"},{"node":"C","offset":[0,18],"text":"C"}]}});
        let before=render("geometry-diagram",&params).unwrap();
        let report=figures::clip::find(&before.svg).unwrap();
        assert!(report.is_clipped(),"{report:?}");
        let fit=clip_check::check("geometry-diagram",&params,true,render_context("geometry-diagram",&params,true).unwrap());
        assert!(fit.clip.is_none()&&fit.refit.is_some(),"{:?}",fit.clip);
        assert!(!figures::clip::find(&fit.svg).unwrap().is_clipped());
        let [ml,mr,mt,mb]=report.overflow().map(|d|if d>0.0{(d as f64).ceil()+4.0}else{0.0});
        assert!(ml>0.0&&mt>0.0&&mr==0.0&&mb==0.0,"{}",figures::clip::describe(&report));
        assert_eq!(fit.spec.params["width"],json!(390.0+ml));
        assert_eq!(fit.spec.params["height"],json!(285.0+mt));
        let diagram:Json=serde_json::from_str(fit.spec.params["diagram"].as_str().unwrap()).unwrap();
        assert_eq!(diagram["nodes"]["A"],json!([-8.0+ml,40.0+mt]));
        assert_eq!(diagram["labels"][0]["at"],json!([120.0+ml,120.0+mt]));
        assert_eq!(diagram["labels"][1]["offset"],json!([0,18]),"node-relative offsets are left alone");
        assert!(figures::clip::translated_only(&before.svg,&fit.svg,ml as f32,mt as f32));
        assert_eq!(cheap_figure::svg_texts(&before.svg),cheap_figure::svg_texts(&fit.svg));
        // Through the loop: the render reply reports the refit, the agent's original final is the
        // same refit spec, so it is accepted and judged as the whole figure.
        let replies=[cmd_get("geometry-diagram"),cmd_render("geometry-diagram",&params),cmd_final("geometry-diagram",&params)];
        let (run,chat,asked)=clip_run(&replies,&clip_on());
        assert!(run.error.is_none(),"{:?}",run.error);
        assert_eq!(run.spec.as_ref().unwrap(),&fit.spec);
        assert_eq!(asked.len(),1);
        assert!(chat.seen[2].last().unwrap().text.contains("Canvas refit in code: ink ran past the canvas edge"));
        assert!(run.note.ends_with("The canvas was enlarged in code so no ink is cut off."),"{}",run.note);
        // A free label the generator holds inside the old canvas would sit elsewhere on the new
        // one: that is not a pure move, so no refit is made and the agent repairs it instead.
        let mut held=params.clone();held["diagram"]["labels"][0]["at"]=json!([2,120]);
        let r=clip_check::check("geometry-diagram",&held,true,render_context("geometry-diagram",&held,true).unwrap());
        assert!(r.refit.is_none()&&r.clip.is_some());
        // A refit beyond the generator's largest canvas is not made: the agent repairs it instead.
        let mut huge=params.clone();huge["width"]=json!(1600);
        let r=clip_check::check("geometry-diagram",&huge,true,render_context("geometry-diagram",&huge,true).unwrap());
        assert!(r.refit.is_none()&&r.clip.is_some());
        // A generator without a canvas parameter is never refit.
        let fbd=clipped_fbd();
        let r=clip_check::check("free-body-diagram",&fbd,true,render_context("free-body-diagram",&fbd,true).unwrap());
        assert!(r.refit.is_none()&&r.clip.is_some());
    }

    /// Every registered generator, drawn the way the agent draws it from its opening state (with
    /// and without a reference image), cuts no ink at the canvas edge.
    #[test]
    fn no_registered_generator_cuts_ink_at_its_defaults(){
        let mut cut=Vec::new();
        for d in registry() {
            for has_reference in [false,true] {
                let Ok(r)=render_context(d.id,&json!({}),has_reference) else { continue };
                let report=figures::clip::find(&r.svg).unwrap_or_else(||panic!("{} is unreadable",d.id));
                if report.is_clipped() { cut.push(format!("{} ({has_reference}): {}",d.id,figures::clip::describe(&report))); }
            }
        }
        assert!(registry().len()>150);
        assert!(cut.is_empty(),"{}",cut.join("\n"));
    }
}

#[cfg(test)]
mod strict_and_docs_tests {
    //! `CHEAPIMPORT_STRICT_TOOLS` and `CHEAPIMPORT_FIELD_DOCS`.
    use super::*;

    /// Replays canned replies and keeps every user turn the loop sent.
    struct Replay { replies: Vec<String>, users: Vec<String> }
    impl Replay {
        fn new(replies: &[Json]) -> Self { Self { replies: replies.iter().rev().map(Json::to_string).collect(), users: Vec::new() } }
    }
    impl Chat for Replay {
        fn chat(&mut self, turns: &[Turn]) -> Result<String, String> {
            if let Some(t) = turns.last().filter(|t| t.role == "user") { self.users.push(t.text.clone()); }
            Ok(self.replies.pop().unwrap_or_else(|| json!({"cannot":"out of replies"}).to_string()))
        }
    }
    /// Rejects every figure with one fixed problem.
    struct Rejects(usize);
    impl Judge for Rejects {
        fn judge(&mut self, _: &str, _: &[u8], _: Option<&[u8]>) -> Result<Verdict, String> {
            self.0 += 1;
            Ok(Verdict { matches: false, problems: vec!["sectors are rotated a quarter turn".into()] })
        }
    }

    fn reference_svg() -> String {
        let d = find("pie-chart").unwrap();
        d.svg(&figures::start_params(d))
    }
    fn pic() -> Vec<u8> {
        figures::to_png(&reference_svg(), 1.0).unwrap()
    }
    fn strict() -> CheapContext { CheapContext::default().with_tool_flags(true, false) }
    fn attempt(replies: &[Json], cheap: &CheapContext) -> (AgentRun, Vec<String>) {
        let mut chat = Replay::new(replies);
        let pic = pic();
        let run = crate::ai::block_on(run_with_reference_budget_async("Copy the figure.", Some(&pic), &mut BlockingChat(&mut chat), None, AgentBudget::DEFAULT, cheap));
        (run, chat.users)
    }
    fn get(id: &str) -> Json { json!({"tool":"get_figure","args":{"id":id}}) }
    fn draw(id: &str, params: Json) -> Json { json!({"tool":"render_figure","args":{"id":id,"params":params}}) }

    /// Pin the full catalog, preloads, tool replies, recovery steps and final spec. The same SVG
    /// can rasterize differently depending on the system fonts. Compare each PNG byte for byte
    /// with the local render and use the corresponding SVG in the cross-platform snapshot.
    fn transcript_digest(cheap: &CheapContext) -> String {
        struct Keep { replies: Vec<String>, all: Vec<Vec<Turn>> }
        impl Chat for Keep {
            fn chat(&mut self, turns: &[Turn]) -> Result<String, String> {
                self.all.push(turns.to_vec());
                Ok(self.replies.pop().unwrap_or_else(|| json!({"cannot":"out of replies"}).to_string()))
            }
        }
        let geo_bad = json!({"diagram":{"nodes":{"A":[10,10],"B":[200,10]},"segments":[{"from":"A","to":"B","width":0},{"from":"A","to":"C"}]}});
        let geo_inline = json!({"diagram":{"segments":[{"from":[10,10],"to":[200,10]}]}});
        let geo_good = json!({"diagram":{"nodes":{"A":[10,10],"B":[200,10]},"segments":[{"from":"A","to":"B"}]}});
        let pie_values = json!({"data":"Red, 3\nBlue, 1"});
        let replies = [get("pie-chart"), draw("pie-chart", pie_values.clone()), json!({"cannot":"no"}),
            draw("geometry-diagram", geo_bad), draw("geometry-diagram", geo_inline), draw("geometry-diagram", geo_good.clone()),
            json!({"final":{"id":"geometry-diagram","params":geo_good.clone(),"note":"line"}})];
        let mut chat = Keep { replies: replies.iter().rev().map(Json::to_string).collect(), all: Vec::new() };
        let pic = pic();
        let run = crate::ai::block_on(run_with_reference_budget_async("Copy the figure.", Some(&pic), &mut BlockingChat(&mut chat), None, AgentBudget::DEFAULT, cheap));
        assert_eq!(chat.all.len(), replies.len());
        let last = chat.all.last().unwrap();
        for (round, turns) in chat.all.iter().enumerate() {
            assert_eq!(turns.len(), (round + 1) * 2);
            for (t, end) in turns.iter().zip(last) {
                assert!(t.role == end.role && t.text == end.text && t.images == end.images, "history changed at round {round}");
                assert!(t.calls.is_empty() && t.answers.is_none());
                assert_eq!(t.mime, "image/png");
            }
        }
        // Build the expected attachments independently of render_context. A change in
        // preview scale, transparency or delivered bytes must still fail this test.
        let preview = |id: &str, values: &Json| {
            let d = find(id).unwrap();
            let svg = d.svg(&build_params_context(d, values, true).0);
            let png = figures::to_png(&svg, 1.0).unwrap();
            (flatten_white(&png).unwrap(), svg)
        };
        let mut expected = [
            (pic, reference_svg()),
            preview("pie-chart", &pie_values),
            preview("geometry-diagram", &geo_good),
        ].into_iter();
        let text: Vec<String> = last.iter().enumerate().map(|(n, t)| {
            let images: Vec<String> = t.images.iter().map(|actual| {
                let (png, svg) = expected.next().expect("unexpected extra image");
                assert!(actual == &png, "wrong image in turn {n}");
                trace::digest(svg.as_bytes())
            }).collect();
            format!("{}\u{1}{}\u{1}{}", t.role, t.text, images.join(","))
        }).collect();
        assert!(expected.next().is_none(), "missing a reference or rendered image");
        let steps: Vec<String> = run.steps.iter().map(|s| format!("{}:{}", s.tool, s.summary)).collect();
        trace::digest(format!("{}\u{2}{}\u{2}{:?}", text.join("\u{3}"), steps.join("\u{3}"), run.spec).as_bytes())
    }

    #[test]
    fn preview_raster_keeps_scale_ink_and_a_white_background_without_fonts() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="8">
            <rect width="8" height="8" fill="#1166cc"/>
            <rect x="8" width="8" height="8" fill="black" fill-opacity="0.5"/>
        </svg>"##;
        let raw = figures::to_png(svg, 1.0).unwrap();
        let png = flatten_white(&raw).unwrap();
        let image = image::load_from_memory_with_format(&png, image::ImageFormat::Png).unwrap().to_rgba8();
        assert_eq!(image.dimensions(), (24, 8));
        assert_eq!(image.get_pixel(4, 4).0, [17, 102, 204, 255]);
        let [r, g, b, alpha] = image.get_pixel(12, 4).0;
        assert!((127..=128).contains(&r) && r == g && r == b && alpha == 255);
        assert_eq!(image.get_pixel(20, 4).0, [255; 4]);
    }

    #[test]
    fn prefill_and_geo_friendly_off_keep_the_whole_transcript_byte_identical() {
        assert_eq!(transcript_digest(&CheapContext::default()), "c9e4e498cefc84acd43fcf4373b94d2011d11c018d28e96c81391f1b6798bbfd");
        let preload = CheapContext { preload: vec!["pie-chart", "bar-chart"], ..CheapContext::default() };
        assert_eq!(transcript_digest(&preload), "d79b661da5b5bb7835bc19c10712a36b0805a297157f2635a07fcfe46be14714");
        let docs = CheapContext { preload: vec!["pie-chart"], ..CheapContext::default() }.with_tool_flags(true, true);
        assert_eq!(transcript_digest(&docs), "5dd6ec520b167b86af7c4a92e20743dd0f1f8dcd01aa939b325ba5981fe0de73");
    }

    #[test]
    fn flags_off_keep_schemas_and_tool_replies_as_today() {
        for d in registry() {
            for has_reference in [false, true] {
                let args = json!({"id": d.id});
                assert_eq!(tool_get_docs(&args, has_reference, false), tool_get_context(&args, has_reference), "{}", d.id);
            }
        }
        assert_eq!(CheapContext::default().with_tool_flags(false, false), CheapContext::default());
        // A value out of range is clamped and rendered with today's note, and nothing is appended.
        let params = json!({"xmin":0,"xmax":10,"ymin":0,"ymax":3500,"equations":""});
        let (run, users) = attempt(&[get("coordinate-grid"), draw("coordinate-grid", params.clone())], &CheapContext::default());
        let rendered = render_context("coordinate-grid", &params, true).unwrap();
        assert_eq!(users[2], format!("{}\n(6 turns left)", render_feedback_with_contract("coordinate-grid", &rendered, None)));
        assert!(users[2].contains(r#"param "ymax": asked 3500, used 1000.0 (out of range or not an option)"#), "{}", users[2]);
        assert_eq!(users[1], format!("{}\n(7 turns left)", tool_get_context(&json!({"id":"coordinate-grid"}), true).unwrap()));
        assert!(users.iter().all(|u| !u.contains("Not rendered") && !u.contains("What this render shows") && !u.contains("rule:")));
        assert!(run.steps.iter().all(|s| s.tool != "strict_check"));
    }

    #[test]
    fn strict_tools_refuse_out_of_range_unknown_and_unlisted_values_with_the_valid_ones() {
        let defs = |id: &str| context_param_defs(find(id).unwrap(), true);
        let issues = strict_tools::param_issues(&defs("coordinate-grid"), &json!({"ymax":3500,"width":300,"xnum":"Every 3rd line","minor":2.5,"square":"false","show_answers":null,"title":5}));
        let text = issues.join("\n");
        assert_eq!(issues.len(), 5, "{text}");
        assert!(text.contains(r#""ymax" (y-axis to): 3500 is outside its range -1000..1000; nearest valid value 1000"#), "{text}");
        assert!(text.contains(r#""width" is not a parameter of this generator"#), "{text}");
        assert!(text.contains(r#""Every 3rd line" is not one of its choices (Every line | Every 2nd line | Every 5th line | Every 10th line | No numbers); no choice has 3; nearest valid choice: "Every 2nd line""#), "{text}");
        assert!(text.contains(r#""minor" (Minor gridlines per step): 2.5 is not a whole number; it takes whole numbers 0..10; nearest valid value 3"#), "{text}");
        assert!(text.contains(r#""square" (Square cells): "false" is not true or false; send false without quotes"#), "{text}");
        // Equal distance either side names both neighbours; spelling and case get the exact choice.
        let bp = strict_tools::param_issues(&defs("box-plot"), &json!({"numbers":"Every 3rd tick"})).join("");
        assert!(bp.contains(r#"nearest valid choice: "Every 2nd tick" or "Every 4th tick""#), "{bp}");
        assert!(strict_tools::nearest_choice("every 2nd  TICK", &["Every tick", "Every 2nd tick"]).contains(r#""Every 2nd tick" (choices are case- and spelling-exact)"#));
        assert!(strict_tools::nearest_choice("Every 12th tick", &["Every tick", "Every 2nd tick", "Every 10th tick"]).contains(r#""Every 10th tick""#));
        assert!(strict_tools::nearest_choice("Purple stripes", &["Red", "Blue"]).starts_with("no choice is close"));
        // What the renderer applies as sent is not refused: a number for a numeric choice or text,
        // a list for a list, a null (left out), an in-range number.
        assert!(strict_tools::param_issues(&defs("venn-diagram"), &json!({"sets":3,"counts":[1,2,3,4,5,6,7,8],"title":null,"a_name":7})).is_empty());
        assert!(strict_tools::param_issues(&defs("coordinate-grid"), &json!({"ymax":1000,"minor":2,"square":false})).is_empty());

        // In the loop: nothing is rendered, the reply lists every problem, and a corrected call renders.
        let bad = json!({"xmin":0,"xmax":10,"ymin":0,"ymax":3500,"equations":"","width":300});
        let good = json!({"xmin":0,"xmax":10,"ymin":0,"ymax":1000,"ystep":100,"equations":""});
        let (run, users) = attempt(&[get("coordinate-grid"), draw("coordinate-grid", bad.clone()), json!({"final":{"id":"coordinate-grid","params":bad,"note":"grid"}}), draw("coordinate-grid", good)], &strict());
        assert!(users[2].starts_with("Not rendered: 2 parameter values are outside what coordinate-grid accepts."), "{}", users[2]);
        assert!(users[2].contains("nearest valid value 1000") && users[2].ends_with("(6 turns left)"), "{}", users[2]);
        assert!(users[3].starts_with("Not rendered:"), "a final is checked too: {}", users[3]);
        assert!(users[4].starts_with("Rendered coordinate-grid.") && users[4].contains("Every value was applied as asked."), "{}", users[4]);
        // A number sent to a choice or text it is read as is applied, and not reported as a problem.
        let venn = json!({"sets":3,"a_name":7,"counts":"1, 2, 3, 4, 5, 6, 7, 8"});
        let (_, users) = attempt(&[get("venn-diagram"), draw("venn-diagram", venn.clone())], &strict());
        assert!(users[2].starts_with("Rendered venn-diagram.") && users[2].contains("Every value was applied as asked."), "{}", users[2]);
        let (_, users) = attempt(&[get("venn-diagram"), draw("venn-diagram", venn)], &CheapContext::default());
        assert!(users[2].contains(r#"param "sets": asked 3, used "3""#), "off keeps today's note: {}", users[2]);
        let tools: Vec<&str> = run.steps.iter().map(|s| s.tool.as_str()).collect();
        assert_eq!(tools, ["get_figure", "strict_check", "strict_check", "render_figure", "discover_fallback", "cannot"]);
        assert!(run.error.is_none(), "a refusal is not a bad reply: {:?}", run.error);
    }

    #[test]
    fn strict_tools_refuse_a_spec_the_reviewer_already_rejected() {
        let pie = json!({"data":"Red, 3\nBlue, 1","title_kind":"None"});
        // The same spec written differently: a default spelled out still normalises to it.
        let same = json!({"data":"Red, 3\nBlue, 1","title_kind":"None","dot":false});
        let other = json!({"data":"Blue, 1\nRed, 3","title_kind":"None"});
        let replies = [get("pie-chart"), draw("pie-chart", pie.clone()), json!({"final":{"id":"pie-chart","params":pie,"note":"pie"}}),
            get("pie-chart"), draw("pie-chart", same.clone()), json!({"final":{"id":"pie-chart","params":same,"note":"pie"}}), draw("pie-chart", other.clone()), json!({"final":{"id":"pie-chart","params":other,"note":"pie"}})];
        let pic = pic();
        let mut chat = Replay::new(&replies);
        let mut judge = Rejects(0);
        let run = crate::ai::block_on(run_with_retries_context_async("Copy.", Some(&pic), &mut BlockingChat(&mut chat), Some(&mut BlockingJudge(&mut judge)), 2, None, None, &strict()));
        let refusals: Vec<&String> = chat.users.iter().filter(|u| u.starts_with("Not rendered: this exact pie-chart spec")).collect();
        assert_eq!(refusals.len(), 2, "render and final of the rejected spec are both refused");
        assert!(refusals[0].contains("the reviewer rejected it for: sectors are rotated a quarter turn."), "{}", refusals[0]);
        assert_eq!(judge.0, 2);
        assert_eq!(run.spec.as_ref().unwrap().params["data"], json!("Blue, 1\nRed, 3"));
        // Off: the same replies render and finish the rejected spec again, and the run stops there.
        let mut chat = Replay::new(&replies);
        let mut judge = Rejects(0);
        let run = crate::ai::block_on(run_with_retries_context_async("Copy.", Some(&pic), &mut BlockingChat(&mut chat), Some(&mut BlockingJudge(&mut judge)), 2, None, None, &CheapContext::default()));
        assert!(chat.users.iter().all(|u| !u.starts_with("Not rendered")));
        assert_eq!(run.spec.as_ref().unwrap().params["data"], json!("Red, 3\nBlue, 1"));
    }

    fn echo(id: &str, params: Json) -> String {
        strict_tools::render_echo(&render_context(id, &params, true).unwrap().svg)
    }

    #[test]
    fn the_render_echo_states_axis_numbers_labels_and_marks() {
        // Graph family: the printed numbers along each axis, their cadence, and the curve.
        let e = echo("coordinate-grid", json!({"xmin":0,"xmax":10,"ymin":0,"ymax":1000,"ystep":100,"ynum":"Every 2nd line","square":false,"equations":"y = 50x","points":"A(4, 200)"}));
        assert!(e.contains("- Numbers in a row (bottom far left, left to right): 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 (11 numbers, evenly every 1)"), "{e}");
        assert!(e.contains("bottom to top): 200, 400, 600, 800, 1000 (5 numbers, evenly every 200)"), "{e}");
        assert!(e.contains(r#""A" ("#) && e.contains("1 round dot or circle") && e.contains("1 sloped or curved line"), "{e}");
        // Number-line family: Every 2nd tick counts from the axis start.
        let e = echo("box-plot", json!({"summary":"12, 18, 22, 27, 35","auto":false,"axis_min":11,"axis_max":37,"axis_step":1,"numbers":"Every 2nd tick"}));
        assert!(e.contains("left to right): 11, 13, 15, 17, 19, 21, ..., 33, 35, 37 (14 numbers, evenly every 2)"), "{e}");
        assert!(e.contains("1 filled rectangle"), "{e}");
        // Region families: where each typed value lands.
        let e = echo("venn-diagram", json!({"sets":"2","a_name":"A","b_name":"B","counts":"14, 6, 9, 21","totals":false}));
        assert!(e.contains("left to right): 14, 9, 6 (3 numbers)"), "the 3rd value sits between the 1st and 2nd: {e}");
        assert!(e.contains(r#""21" (bottom"#), "{e}");
        let e = echo("pie-chart", json!({"data":"Red, 1\nBlue, 1\nGreen, 1\nGold, 1","labels":"Name","key":"None","title_kind":"None"}));
        assert!(e.contains(r#""Red" (upper right)"#) && e.contains(r#""Blue" (lower right)"#) && e.contains(r#""Green" (lower left)"#) && e.contains(r#""Gold" (upper left)"#), "{e}");
        assert!(e.contains("4 filled curved regions"), "{e}");
        // Before-and-after boxes: each label under its own box.
        let e = echo("particle-diagram", json!({"boxes":"Before and after","a_count":3,"a2_count":5,"a_charge":"None","b_count":0,"b2_count":0}));
        assert!(e.contains(r#""Before" (bottom left)"#) && e.contains(r#""After" (bottom right)"#) && e.contains("8 round dots or circles"), "{e}");
    }

    #[test]
    fn strict_tools_append_the_echo_to_renders_and_automatic_final_previews() {
        let params = json!({"data":"Red, 1\nBlue, 1","key":"None","title_kind":"None"});
        let (_, users) = attempt(&[get("pie-chart"), draw("pie-chart", params.clone()), json!({"final":{"id":"pie-chart","params":{"data":"Red, 2\nBlue, 1","key":"None","title_kind":"None"},"note":"pie"}})], &strict());
        assert!(users[2].starts_with("Rendered pie-chart.") && users[2].contains("\nWhat this render shows, read from its drawing"), "{}", users[2]);
        assert!(users[3].starts_with("Your final parameters had not been rendered") && users[3].contains("\nWhat this render shows"), "{}", users[3]);
    }

    #[test]
    fn field_docs_add_rule_lines_and_an_example_under_the_parameters_they_explain() {
        for (id, key, needle) in [
            ("venn-diagram", "counts", "1st = A only (left), 2nd = B only (right), 3rd = A and B (middle), 4th = outside both"),
            ("pie-chart", "data", "starts at 12 o'clock and runs CLOCKWISE"),
            ("particle-diagram", "a2_count", "RIGHT (after) box"),
            ("gas-syringe", "volume", "the plunger's LEFT, gas-side face"),
            ("heating-cooling-curve", "phase_names", "Always in HEATING order, even in Cooling"),
            ("coordinate-grid", "xnum", "counted from 0, not from xmin"),
        ] {
            let on = tool_get_docs(&json!({"id": id}), true, true).unwrap();
            let off = tool_get_context(&json!({"id": id}), true).unwrap();
            let line = off.lines().find(|l| l.starts_with(&format!("  {key} ("))).unwrap();
            let after: Vec<&str> = on.lines().skip_while(|l| *l != line).skip(1).take_while(|l| l.starts_with("    rule: ")).collect();
            assert!(after.iter().any(|r| r.contains(needle)), "{id}.{key}: {after:?}");
            assert!(on.contains(&format!("example params (generic, not any source's values): {}", field_docs::example(id).unwrap())));
            assert!(!off.contains("rule:") && !off.contains("example params"));
            // Removing the additions gives back today's schema exactly.
            let stripped: String = on.lines().filter(|l| !l.starts_with("    rule: ") && !l.starts_with("example params (")).map(|l| format!("{l}\n")).collect();
            assert_eq!(stripped, off, "{id}");
        }
        // Preloaded schemas and a get_figure reply in the loop carry them too.
        assert!(cheap_figure::preload_text(&["venn-diagram"], true, true).contains("    rule: Two overlapping sets"));
        let docs = CheapContext::default().with_tool_flags(false, true);
        let (_, users) = attempt(&[get("pie-chart")], &docs);
        assert!(users[1].contains("    rule: 1st line's sector starts at 12 o'clock"), "{}", users[1]);
    }

    #[test]
    fn every_documented_parameter_exists_and_every_example_is_valid_and_renders() {
        for (id, key, rule) in field_docs::RULES {
            let d = find(id).unwrap_or_else(|| panic!("no generator {id}"));
            assert!((d.params)().iter().any(|p| p.key == *key), "{id} has no parameter {key}");
            assert!(!rule.is_empty() && rule.chars().count() <= 200 && !rule.contains('\n'), "{id}.{key}");
        }
        let documented: BTreeSet<&str> = field_docs::RULES.iter().map(|(id, _, _)| *id).collect();
        for id in &documented { assert!(field_docs::example(id).is_some(), "{id} has rules but no example"); }
        for (id, example) in field_docs::EXAMPLES {
            let params: Json = serde_json::from_str(example).unwrap_or_else(|e| panic!("{id}: {e}"));
            let d = find(id).unwrap();
            assert_eq!(strict_tools::param_issues(&context_param_defs(d, true), &params), Vec::<String>::new(), "{id}");
            let r = render_context(id, &params, true).unwrap_or_else(|e| panic!("{id}: {e}"));
            assert!(r.notes.is_empty(), "{id}: {:?}", r.notes);
        }
    }

    fn prefill(block: Json) -> CheapContext {
        CheapContext::default().with_input_flags(Some(&json!({"prefill": block})), true, false)
    }

    #[test]
    fn the_input_flags_read_the_block_only_when_prefill_is_on() {
        let facts = json!({"structure":"A pie chart.","prefill":{"values":[{"key":"Red","value":"3"}]}});
        assert_eq!(CheapContext::default().with_input_flags(Some(&facts), false, false), CheapContext::default());
        assert_eq!(CheapContext::default().with_input_flags(None, true, false), CheapContext::default());
        assert!(CheapContext::default().with_input_flags(Some(&facts), true, false).prefill.is_some());
        assert!(CheapContext::default().with_input_flags(Some(&json!({"prefill":"garbage"})), true, false).prefill.is_none());
        assert!(CheapContext::default().with_input_flags(None, false, true).geo_friendly);
    }

    #[test]
    fn prefill_hands_starting_values_in_the_first_turn_and_every_schema_and_never_overrides_the_agent() {
        let block = json!({"family":"venn_diagram","values":[{"key":"A only","value":"14"},{"key":"B only","value":"6"},{"key":"A and B","value":"9"},{"key":"neither","value":"21"}]});
        let mut cheap = prefill(block);
        cheap.preload = vec!["venn-diagram"];
        // The agent sends its own counts: they are drawn as sent, never replaced by the reading.
        let (run, users) = attempt(&[draw("venn-diagram", json!({"counts":"1, 2, 3, 4"})), get("pie-chart"), draw("bar-chart", json!({"data":"Walk, 1"}))], &cheap);
        assert!(users[0].contains(r#"Starting values for venn-diagram, mapped in code from the separate source reading's structured fields"#), "{}", users[0]);
        assert!(users[0].contains(r#"{"counts":"14, 6, 9, 21","sets":"2"}"#), "{}", users[0]);
        assert!(!users[0].contains("classed this figure as"), "the family's only generator is already offered");
        assert!(users[1].starts_with("Rendered venn-diagram.") && users[1].contains(r#""counts":"1, 2, 3, 4""#), "{}", users[1]);
        // get_figure of another generator carries its own starting values after the schema.
        assert!(users[2].starts_with(&tool_get_context(&json!({"id":"pie-chart"}), true).unwrap()), "{}", users[2]);
        assert!(users[2].contains(r#"Starting values for pie-chart"#) && users[2].contains(r#"A only, 14\nB only, 6"#), "{}", users[2]);
        // So does the schema a first render without get_figure is answered with.
        assert!(users[3].starts_with("Before this generator's first render") && users[3].contains("Starting values for bar-chart"), "{}", users[3]);
        assert_eq!((run.steps[0].tool.as_str(), run.steps[1].tool.as_str()), ("preload_figures", "prefill_offer"));
        // Without a preload, the reading's family is offered with its starting values.
        let (run, users) = attempt(&[], &prefill(json!({"family":"pie_chart","values":[{"key":"Red","value":"3"}]})));
        assert!(users[0].contains("classed this figure as pie_chart; generators made for that kind: pie-chart. Inspect one with get_figure") && users[0].contains(r#"{"data":"Red, 3"}"#), "{}", users[0]);
        assert_eq!(run.steps[0].summary, "starting values; family pie-chart");
        // A block that maps onto nothing adds nothing.
        let (run, users) = attempt(&[], &prefill(json!({"readings":[{"value":2.5}]})));
        assert!(users[0].ends_with("Request: Copy the figure.") || !users[0].contains("Starting values"), "{}", users[0]);
        assert!(run.steps.iter().all(|s| s.tool != "prefill_offer"));
    }

    #[test]
    fn geo_friendly_rewrites_inline_forms_reports_every_problem_and_keeps_valid_diagrams_as_sent() {
        let geo = |d: Json| draw("geometry-diagram", json!({"diagram": d}));
        let inline = json!({"segments":[{"from":[10,10],"to":"200,10","width":0}],"points":[{"at":[200,10]}]});
        let bad = json!({"nodes":{"A":[0,0]},"segments":[{"from":"A","to":"Z"},{"from":"A","to":[50,0],"color":"red-ish"}]});
        let friendly = CheapContext { geo_friendly: true, ..CheapContext::default() };
        let (run, users) = attempt(&[get("geometry-diagram"), geo(inline.clone()), geo(bad.clone()),
            json!({"final":{"id":"geometry-diagram","params":{"diagram":inline.clone()},"note":"a line"}})], &friendly);
        assert!(users[1].ends_with(&format!("{}\n(7 turns left)", figures::geometry_diagram::friendly::DOC)), "{}", users[1]);
        assert!(users[2].starts_with("Rendered geometry-diagram.") && users[2].contains("Every value was applied as asked."), "{}", users[2]);
        assert!(users[3].starts_with("Not rendered: the geometry-diagram has 2 problems; nothing was drawn."), "{}", users[3]);
        assert!(users[3].contains("- diagram.segments[0]: Unknown node \"Z\"; known nodes: (50,0), A; or give the point inline as [x, y]") && users[3].contains("- diagram.segments[1]: Color \"red-ish\" must be #rrggbb"), "{}", users[3]);
        // The final is the same canonical spec that was rendered, so it is accepted without another preview.
        let spec = run.spec.expect("the final is accepted");
        let saved: Json = serde_json::from_str(spec.params["diagram"].as_str().unwrap()).unwrap();
        assert_eq!(saved, figures::geometry_diagram::friendly::normalize(&inline).0);
        assert_eq!(saved["segments"][0], json!({"from":"(10,10)","to":"(200,10)"}));
        assert!(run.steps.iter().any(|s| s.tool == "geo_check") && run.steps.iter().all(|s| !s.summary.contains("automatic final preview")));
        // A diagram the strict parser already accepts is drawn exactly as sent, spacing and all.
        let valid = r#"{ "nodes": {"A": [10, 10], "B": [200, 10]},   "segments": [{"from": "A", "to": "B"}] }"#;
        let (run, _) = attempt(&[get("geometry-diagram"), geo(json!(valid)), json!({"final":{"id":"geometry-diagram","params":{"diagram":valid},"note":"a line"}})], &friendly);
        assert_eq!(run.spec.unwrap().params["diagram"], json!(valid));
        // Off: today's first-error reply for the same inline diagram.
        let (_, users) = attempt(&[get("geometry-diagram"), geo(inline)], &CheapContext::default());
        assert!(users[2].starts_with("Error: Invalid diagram JSON: unknown field `at`") && !users[2].contains("Not rendered"), "{}", users[2]);
        // A final that still cannot be drawn counts as a bad reply, as without the flag.
        let fin = json!({"final":{"id":"geometry-diagram","params":{"diagram":bad},"note":"x"}});
        let (run, _) = attempt(&[get("geometry-diagram"), fin.clone(), fin.clone(), fin], &friendly);
        assert!(run.error.as_deref().unwrap_or("").starts_with("the final figure was invalid (Not rendered: the geometry-diagram has 2 problems"), "{:?}", run.error);
    }

}

#[cfg(test)]
mod catalog_text_tests {
    /// Moved from the figures crate's coordinate-grid test, which cannot see the agent's catalog.
    #[test]
    fn coordinate_grid_new_controls_are_in_the_agents_catalog() {
        for k in ["x_left_extension", "x_right_extension", "y_bottom_extension", "y_top_extension", "x_major_every", "y_major_every",
                  "x_major_style", "y_major_style", "point_radius", "pt_outline"] {
            assert!(super::catalog_text().contains(k), "{k}");
        }
    }

    #[test]
    fn coordinate_grid_number_halo_is_in_the_agents_catalog() {
        assert!(super::catalog_text().contains("number_halo (White backing around axis numbers): bool true/false, default true"));
    }
}
