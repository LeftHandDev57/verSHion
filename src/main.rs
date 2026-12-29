// No console window behind the app on Windows (release builds; headless hooks are for development).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

//! verSHion desktop binary: native entry, headless hooks, and the eframe adapter.
use eframe::egui;
use vershion::{
    ai, ditto, examui, figfit, figure_agent, figure_eval, figures, formats, import_eval, model, platform, store, App, Settings,
};

/// eframe adapter for the host-agnostic [`vershion::App`].
struct Desktop {
    app: App,
}

impl Desktop {
    fn new(ctx: &egui::Context) -> Self {
        Desktop { app: App::new_from(ctx) }
    }
}

impl eframe::App for Desktop {
    fn on_exit(&mut self) {
        vershion::mom::desktop_browser::stop();
        // The question checker this app started (macOS and Windows have no parent-death signal).
        vershion::mom::localengine::stop();
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.app.raw_input_hook(ctx, raw);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.app.ui(ui);
    }
}

/// Headless pre-window handling: VERSHION_TESTING=1 clears the store dir
/// (double-guarded), VERSHION_SELFTEST=1 / VERSHION_SEED=1 build the app,
/// seed optionally, and print the count line with no window. Returns true if
/// the process should exit after printing.
fn handle_headless() -> bool {
    let xdg_set = std::env::var_os("XDG_DATA_HOME")
        .map(|v| !v.is_empty())
        .unwrap_or(false);

    if vershion::env_var("VERSHION_TESTING").as_deref() == Ok("1") {
        if !xdg_set {
            eprintln!("VERSHION_TESTING=1 refused: XDG_DATA_HOME must be set explicitly");
            std::process::exit(1);
        }
        let dir = store::store_dir();
        if dir.file_name().map(|n| n == "vershion").unwrap_or(false) {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    let selftest =
        vershion::env_var("VERSHION_SELFTEST").as_deref() == Ok("1")
            || vershion::env_var("VERSHION_SEED").as_deref() == Ok("1");
    if !selftest {
        return false;
    }
    let ctx = egui::Context::default();
    let mut app = App::new_from(&ctx);
    if vershion::env_var("VERSHION_SEED").as_deref() == Ok("1") {
        app.seed_demo();
    }
    println!(
        "SELFTEST OK banks={} exams={} imports={} exports={}",
        app.store.banks.len(),
        app.store.exams.len(),
        app.store.imports.len(),
        app.store.exports.len()
    );
    true
}

fn main() -> Result<(), eframe::Error> {
    // Copy the pre-rename data dir once, then install the filesystem backend.
    store::migrate_legacy_dir();
    store::init(Box::new(store::FsBackend::from_env()));
    // Headless one-shot: VERSHION_RENDER_FIG=<figure id> [VERSHION_FIG_PARAMS='{"formula":"NH3"}']
    // VERSHION_OUT=<file.png> renders a Figures-tab figure to a PNG (strings/bools/numbers).
    if let Ok(id) = vershion::env_var("VERSHION_RENDER_FIG") {
        let def = figures::registry().into_iter().find(|d| d.id == id).unwrap_or_else(|| panic!("no figure {id}"));
        let over: serde_json::Value = vershion::env_var("VERSHION_FIG_PARAMS").ok().and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default();
        let p = figures::params_from_json(&def, &over);
        let png = figures::to_png(&(def.render)(&p), 1.5).expect("render");
        std::fs::write(vershion::env_var("VERSHION_OUT").expect("VERSHION_OUT"), png).expect("write");
        return Ok(());
    }
    // Headless: DAD_EVAL=harness/evals.json runs the question-writing harness (see src/mom/harness.rs).
    #[cfg(not(target_arch = "wasm32"))]
    if vershion::env_var("DAD_REJUDGE").is_ok() {
        if let Err(e) = vershion::mom::harness::rejudge_from_env() {
            eprintln!("rejudge: {e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if vershion::env_var("DAD_EVAL").is_ok() {
        if let Err(e) = vershion::mom::harness::run_from_env() {
            eprintln!("harness: {e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    // Headless one-shot: DAD_AUTHOR="<what the teacher asked for>" writes a MyOpenMath question with the
    // configured AI, tests and repairs it against the engine (DAD_ENGINE, default http://127.0.0.1:8791),
    // prints the log and the question file, and exits 0 only if it passed. DAD_AI_PROVIDER / DAD_AI_MODEL
    // override the saved settings, DAD_AI_THINK sets reasoning (off/low/medium/high), DAD_TOOLS=1 gives it the reference as a function tool; DAD_TRIES caps the attempts (default 4).
    // The MyOpenMath helper server for the web app: DAD_BROWSER_SERVER=127.0.0.1:8793
    // DAD_BROWSER_TOKENS=<token>[,<token>…] (each teacher's access code; required).
    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(addr) = vershion::env_var("DAD_BROWSER_SERVER") {
        let tokens: Vec<String> = vershion::env_var("DAD_BROWSER_TOKENS").unwrap_or_default()
            .split(',').map(|s| s.trim().to_string()).filter(|s| s.len() >= 8).collect();
        if tokens.is_empty() {
            eprintln!("Set DAD_BROWSER_TOKENS to at least one access code of 8 or more characters.");
            std::process::exit(2);
        }
        if let Err(e) = vershion::mom::browserd::serve(&addr, tokens) { eprintln!("{e}"); std::process::exit(1); }
        return Ok(());
    }

    // Headless add: DAD_POST=<question.php> DAD_POST_CID=<course> DAD_POST_AID=<assessment>
    // [DAD_POST_SAVE=1] opens D.A.D's MyOpenMath browser (a window; sign in there the first time),
    // fills the assessment's Add New Question editor, and saves it when DAD_POST_SAVE=1.
    // DAD_POST_LIST=1 instead prints the courses (and the assessments of DAD_POST_CID).
    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(path) = vershion::env_var("DAD_POST") {
        use vershion::mom::{chrome::Chrome, poster};
        let num = |k: &str| vershion::env_var(k).ok().and_then(|v| v.parse::<u64>().ok());
        let profile = vershion::store::store_dir().join("mom").join("browser");
        let chrome = match Chrome::launch(&profile, false) { Ok(c) => c, Err(e) => { eprintln!("{e}"); std::process::exit(1) } };
        let code = (|| -> Result<i32, String> {
            let mut tab = chrome.tab()?;
            // DAD_POST_EVAL=<js>: print what a script says about the page as it is (debugging).
            if let Ok(js) = vershion::env_var("DAD_POST_EVAL") {
                println!("{}", tab.eval(&js)?);
                return Ok(0);
            }
            // DAD_POST_ATTACH=1: the tab shows a just-saved question; put it in its assessment.
            if vershion::env_var("DAD_POST_ATTACH").is_ok() {
                println!("{:?}", poster::attach_after_save(&mut tab, &mut |l| eprintln!("{l}"))?);
                return Ok(0);
            }
            if !poster::signed_in(&mut tab)? {
                if let Some((u, p)) = poster::saved_login() { poster::sign_in_with(&mut tab, &u, &p)?; }
            }
            let wait = num("DAD_POST_WAIT").unwrap_or(600);
            if !poster::wait_signed_in(&mut tab, std::time::Duration::from_secs(wait))? {
                return Err("nobody signed in".into());
            }
            eprintln!("signed in");
            if vershion::env_var("DAD_POST_LIST").is_ok() {
                for c in poster::courses(&mut tab)? { println!("course {} {}", c.id, c.name); }
                if let Some(cid) = num("DAD_POST_CID") {
                    for a in poster::assessments(&mut tab, cid)? { println!("assessment {} {}", a.id, a.name); }
                }
                return Ok(0);
            }
            let src = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
            let q = vershion::mom::MomQuestion::parse(&src);
            let (cid, aid) = (num("DAD_POST_CID").ok_or("DAD_POST_CID")?, num("DAD_POST_AID").ok_or("DAD_POST_AID")?);
            let save = vershion::env_var("DAD_POST_SAVE").as_deref() == Ok("1");
            let r = poster::add_question(&mut tab, cid, aid, &q, save, &mut |l| eprintln!("{l}"))?;
            println!("{r:?}");
            Ok(0)
        })();
        let code = match code { Ok(c) => c, Err(e) => { eprintln!("error: {e}"); 1 } };
        if vershion::env_var("DAD_POST_KEEP").is_err() { chrome.close(); }
        std::process::exit(code);
    }

    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(request) = vershion::env_var("DAD_AUTHOR") {
        let mut settings: Settings = store::load_json("settings.json").unwrap_or_default();
        if let Ok(p) = vershion::env_var("DAD_AI_PROVIDER") { settings.ai_provider = p; }
        if let Ok(m) = vershion::env_var("DAD_AI_MODEL") { settings.ai_model = m; }
        let mut cfg = ai::AiCfg::from(&settings);
        cfg.think = vershion::env_var("DAD_AI_THINK").ok();
        let mut chat = vershion::mom::author::ModelChat { cfg: &cfg, tools: vershion::env_var("DAD_TOOLS").is_ok_and(|v| v == "1"), reference_image: None, video_help: None };
        let mut engine = vershion::mom::author::HttpEngine {
            base: vershion::env_var("DAD_ENGINE").unwrap_or_else(|_| "http://127.0.0.1:8791".into()),
        };
        let tries = vershion::env_var("DAD_TRIES").ok().and_then(|t| t.parse().ok()).unwrap_or(4);
        eprintln!("authoring with {} / {}", cfg.provider, cfg.model);
        let run = vershion::mom::author::author(&request, &mut chat, &mut engine, tries);
        for line in &run.log { eprintln!("{line}"); }
        if let Some(e) = &run.error { eprintln!("error: {e}"); }
        for p in &run.problems { eprintln!("  problem: {p}"); }
        if let Some(q) = &run.question { println!("{}", q.emit()); }
        vershion::mom::localengine::stop();
        std::process::exit(if run.passed { 0 } else { 1 });
    }
    // Headless one-shot: VERSHION_FIND_MODELS=1 runs the Settings "Find models" check against the configured
    // provider and prints the note and the models kept.
    #[cfg(not(target_arch = "wasm32"))]
    if vershion::env_var("VERSHION_FIND_MODELS").as_deref() == Ok("1") {
        let settings: Settings = store::load_json("settings.json").unwrap_or_default();
        let cfg = ai::AiCfg::from(&settings);
        match ai::check_models(&cfg, &|d, n| eprintln!("checking {d}/{n}")) {
            Ok(c) => {
                println!("{}", ai::checked_note(&c));
                println!("kept: {}", c.ok.join(", "));
            }
            Err(e) => {
                eprintln!("find models failed: {e}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    // Headless one-shot: VERSHION_IMPORT_EVAL=<file.pdf> VERSHION_IMPORT_TRUTH=<reference.parrot.json> [VERSHION_EVAL_CACHE=<dir>]
    // [VERSHION_EVAL_REPLAY=1] [VERSHION_EVAL_OUT=<report.json>] [VERSHION_EVAL_MODEL=<model>] [VERSHION_HINT=...] converts the
    // PDF page by page through the configured provider and scores it against the reference. Set VERSHION_STORE_DIR to a scratch
    // folder (the import crops pictures into the store). REPLAY scores the cached replies and makes no model call.
    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(pdf) = vershion::env_var("VERSHION_IMPORT_EVAL") {
        let truth_path = vershion::env_var("VERSHION_IMPORT_TRUTH").unwrap_or_else(|_| panic!("VERSHION_IMPORT_TRUTH=<reference.parrot.json> is required"));
        let truth = import_eval::read_reference(&truth_path).unwrap_or_else(|e| panic!("{e}"));
        // VERSHION_EVAL_DUMP=<dir> writes the PDF's pages and the current prompt there and stops (no model call).
        if let Ok(dir) = vershion::env_var("VERSHION_EVAL_DUMP") {
            let bytes = std::fs::read(&pdf).unwrap_or_else(|e| panic!("cannot read {pdf}: {e}"));
            let hint = vershion::env_var("VERSHION_HINT").unwrap_or_default();
            match import_eval::dump_pages(&bytes, &hint, std::path::Path::new(&dir)) {
                Ok(n) => println!("wrote {n} pages and prompt.txt to {dir}"),
                Err(e) => {
                    eprintln!("dump failed: {e}");
                    std::process::exit(1);
                }
            }
            return Ok(());
        }
        let settings: Settings = store::load_json("settings.json").unwrap_or_default();
        let mut cfg = ai::AiCfg::from(&settings);
        if let Ok(m) = vershion::env_var("VERSHION_EVAL_MODEL") {
            cfg.model = m;
        }
        let cache = vershion::env_var("VERSHION_EVAL_CACHE").ok().map(std::path::PathBuf::from);
        let replay = vershion::env_var("VERSHION_EVAL_REPLAY").as_deref() == Ok("1");
        let hint = vershion::env_var("VERSHION_HINT").unwrap_or_default();
        // VERSHION_IMPORT_GOT=<bank file> scores an already converted bank (an export of an earlier import) instead of
        // converting: no model call, so no credits.
        let converted = match vershion::env_var("VERSHION_IMPORT_GOT") {
            Ok(got) => import_eval::read_reference(&got),
            Err(_) => {
                let bytes = std::fs::read(&pdf).unwrap_or_else(|e| panic!("cannot read {pdf}: {e}"));
                import_eval::convert_pdf(&bytes, &hint, &cfg, cache.as_deref(), replay)
            }
        };
        match converted {
            Ok(got) => {
                let report = import_eval::compare(&truth, &got);
                print!("{}", report.summary());
                if let Ok(out) = vershion::env_var("VERSHION_EVAL_OUT") {
                    let _ = std::fs::write(&out, serde_json::to_string_pretty(&report).unwrap_or_default());
                }
            }
            Err(e) => {
                eprintln!("import eval failed: {e}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    // Headless one-shot: VERSHION_CHECK_EVAL=<bank.ditto.json> with VERSHION_CHECK_DUMP=<dir> writes the answer-check prompts there, or
    // VERSHION_CHECK_REPLAY=<dir> measures the replies cached there (chunk-N.txt) against the bank's answers. No model call is made.
    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(path) = vershion::env_var("VERSHION_CHECK_EVAL") {
        let truth = import_eval::read_reference(&path).unwrap_or_else(|e| panic!("{e}"));
        if let Ok(dir) = vershion::env_var("VERSHION_CHECK_DUMP") {
            match vershion::answer_check::dump_prompts(&truth, std::path::Path::new(&dir)) {
                Ok(n) => println!("wrote {n} prompts to {dir}"),
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            }
        } else if let Ok(dir) = vershion::env_var("VERSHION_CHECK_REPLAY") {
            match vershion::answer_check::replay_quality(&truth, std::path::Path::new(&dir)) {
                Ok(q) => println!("{}\nSCORE {:.1}", q.summary(), q.score()),
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            }
        }
        return Ok(());
    }
    if vershion::env_var("VERSHION_FIGURE_CATALOG").as_deref() == Ok("1") {
        println!("{}", figure_agent::catalog_text());
        return Ok(());
    }
    // Headless: VERSHION_FIGURE_HANDLES=1 prints every figure's drag handles at its opening state, one per
    // line: <id>\t<actions: drag,click,scroll,label>\t<inline-edit key or ->\t<tip> (the parity probe reads it).
    if vershion::env_var("VERSHION_FIGURE_HANDLES").as_deref() == Ok("1") {
        for d in figures::registry() {
            let p = figures::start_params(&d);
            let size = figures::svg_size(&(d.render)(&p));
            for h in d.handles(&p, size) {
                let acts: Vec<&str> = [(h.drag.is_some(), "drag"), (h.click.is_some() || h.click_at.is_some(), "click"), (h.scroll.is_some(), "scroll"), (h.label_drag, "label")]
                    .into_iter()
                    .filter_map(|(on, name)| on.then_some(name))
                    .collect();
                println!("{}\t{}\t{}\t{}", d.id, acts.join(","), h.edit.or(h.edit_at.as_ref().map(|e| e.0)).unwrap_or("-"), h.tip.replace(['\t', '\n'], " "));
            }
        }
        return Ok(());
    }
    // Headless one-shot: VERSHION_FIGURE_EVAL=<cases.json> [VERSHION_EVAL_REPEATS=3] [VERSHION_EVAL_ONLY=<name part>]
    // [VERSHION_EVAL_OUT=<report.json>] runs the figure agent's eval cases against the configured provider.
    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(path) = vershion::env_var("VERSHION_FIGURE_EVAL") {
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {path}: {e}"));
        let base = std::path::Path::new(&path).parent().map(|p| p.to_path_buf()).unwrap_or_default();
        let mut cases = figure_eval::parse_cases(&text).unwrap_or_else(|e| panic!("{e}"));
        if let Ok(only) = vershion::env_var("VERSHION_EVAL_ONLY") {
            cases.retain(|c| c.name.contains(&only) || c.level == only);
        }
        let bad: Vec<String> = cases.iter().flat_map(|c| figure_eval::validate(c, &base).into_iter().map(move |p| format!("{}: {p}", c.name))).collect();
        if !bad.is_empty() {
            eprintln!("invalid cases:\n{}", bad.join("\n"));
            std::process::exit(1);
        }
        let repeats = vershion::env_var("VERSHION_EVAL_REPEATS").ok().and_then(|n| n.parse().ok()).unwrap_or(3);
        let settings: Settings = store::load_json("settings.json").unwrap_or_default();
        let mut cfg = ai::AiCfg::from(&settings);
        // VERSHION_EVAL_MODEL=<model> tries another model without touching settings.json.
        if let Ok(m) = vershion::env_var("VERSHION_EVAL_MODEL") {
            cfg.model = m;
        }
        let started=ai::begin_service(&cfg,"figure",0).unwrap_or_else(|e|panic!("cannot start figure evaluation: {e}"));
        let cfg=started.cfg;
        let mut judge_cfg = cfg.clone();
        if let Ok(m) = vershion::env_var("VERSHION_JUDGE_MODEL") {
            judge_cfg.model = m;
        }
        let mut judge = figure_eval::ModelJudge::new(&judge_cfg);
        let judging = vershion::env_var("VERSHION_EVAL_JUDGE").as_deref() == Ok("1");
        // VERSHION_EVAL_TRIES=<n> lets each run take up to n reviewed attempts (needs the judge).
        let tries = vershion::env_var("VERSHION_EVAL_TRIES").ok().and_then(|n| n.parse().ok()).unwrap_or(1);
        let results = figure_eval::run_all_tries(
            &cases,
            repeats,
            &base,
            &mut figure_agent::ModelChat::new(&cfg),
            if judging || tries > 1 { Some(&mut judge) } else { None },
            tries,
            |m| eprintln!("running {m}"),
        );
        // Pictures to look at: VERSHION_EVAL_PICS=<dir> saves each final figure and each reference.
        if let Ok(dir) = vershion::env_var("VERSHION_EVAL_PICS") {
            std::fs::create_dir_all(&dir).expect("pics dir");
            for (c, r) in cases.iter().zip(&results) {
                if let Some(Ok(png)) = c.reference.as_ref().map(|x| figure_eval::reference_png(x, &base)) {
                    std::fs::write(format!("{dir}/{}-ref.png", c.name), png).expect("write");
                }
                for (i, run) in r.runs.iter().enumerate() {
                    if let Some(png) = &run.png {
                        std::fs::write(format!("{dir}/{}-{}.png", c.name, i + 1), png).expect("write");
                    }
                }
            }
        }
        println!("{}", figure_eval::format_report(&results));
        if let Ok(out) = vershion::env_var("VERSHION_EVAL_OUT") {
            std::fs::write(out, serde_json::to_string_pretty(&results).unwrap_or_default()).expect("write");
        }
        return Ok(());
    }
    // Headless one-shot: VERSHION_FIGURE_AGENT="<request>" VERSHION_OUT=<file.png> runs the figure
    // agent loop against the configured provider, prints each step and the chosen figure spec.
    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(request) = vershion::env_var("VERSHION_FIGURE_AGENT") {
        let settings: Settings = store::load_json("settings.json").unwrap_or_default();
        let started=ai::begin_service(&ai::AiCfg::from(&settings),"figure",0).unwrap_or_else(|e|panic!("cannot start figure operation: {e}"));
        let cfg=started.cfg;
        let reference = vershion::env_var("VERSHION_FIGURE_IMAGE").ok().map(|p| std::fs::read(&p).unwrap_or_else(|e| panic!("cannot read {p}: {e}")));
        // With a picture, a reviewer checks each figure against it and the agent gets up to 3 tries.
        let mut judge = figure_agent::ModelJudge::new(&cfg);
        let run = figure_agent::run_with_retries(
            &request,
            reference.as_deref(),
            &mut figure_agent::ModelChat::new(&cfg),
            Some(&mut judge),
            figure_agent::AgentBudget::current().tries,
        );
        if run.tries > 1 {
            eprintln!("took {} attempts", run.tries);
        }
        for s in &run.steps {
            println!("{:<14} {}", s.tool, s.summary);
        }
        if let (Some(png), Ok(path)) = (&run.png, vershion::env_var("VERSHION_OUT")) {
            std::fs::write(path, png).expect("write");
        }
        match run.spec {
            Some(spec) => println!("{}", serde_json::json!({"figure": spec, "note": run.note})),
            None if run.declined.is_some() => println!("declined: {}", run.declined.unwrap_or_default()),
            None => {
                eprintln!("figure agent failed: {}", run.error.unwrap_or_default());
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    // Headless one-shot: VERSHION_REDRAW_ONE=<crop image> [VERSHION_REDRAW_STEM, VERSHION_REDRAW_LABEL,
    // VERSHION_OUT=<file.png>] redraws one figure crop the way the import does and prints one JSON line.
    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(path) = vershion::env_var("VERSHION_REDRAW_ONE") {
        let crop = std::fs::read(&path).unwrap_or_else(|e| panic!("cannot read {path}: {e}"));
        let stem = vershion::env_var("VERSHION_REDRAW_STEM").unwrap_or_default();
        let label = vershion::env_var("VERSHION_REDRAW_LABEL").ok();
        let settings: Settings = store::load_json("settings.json").unwrap_or_default();
        let (run, leak, passed) = ai::redraw_one(crop, &stem, label.as_deref(), &ai::AiCfg::from(&settings));
        if let (Some(png), Ok(out)) = (&run.png, vershion::env_var("VERSHION_OUT")) {
            std::fs::write(out, png).expect("write");
        }
        println!("{}", serde_json::json!({"figure": run.spec, "png": run.png.is_some(), "declined": run.declined, "error": run.error,
            "leak": leak, "tries": run.tries, "review": run.review.as_ref().map(|v| serde_json::json!({"matches": v.matches, "problems": v.problems})),
            "import_accepts": passed, "steps": run.steps.len()}));
        return Ok(());
    }
    // Headless one-shot: VERSHION_REDRAW_AI=<crop image> [VERSHION_REDRAW_STEM, VERSHION_REDRAW_LABEL, VERSHION_OUT=<file.png>,
    // VERSHION_REDRAW_STRONG=1 for "Try a stronger model" on the account route]
    // runs "Make editable with AI" exactly as the question editor does (catalog only, own AI settings) and
    // prints its outcome as one JSON line.
    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(path) = vershion::env_var("VERSHION_REDRAW_AI") {
        let crop = std::fs::read(&path).unwrap_or_else(|e| panic!("cannot read {path}: {e}"));
        let settings: Settings = store::load_json("settings.json").unwrap_or_default();
        let route = vershion::airedraw::route_for(&settings).unwrap_or_else(|hint| panic!("{hint}"));
        let req = vershion::airedraw::Request { crop, stem: vershion::env_var("VERSHION_REDRAW_STEM").unwrap_or_default(), label: vershion::env_var("VERSHION_REDRAW_LABEL").ok(), route, strong: vershion::env_var("VERSHION_REDRAW_STRONG").as_deref() == Ok("1"), question: vershion::env_var("VERSHION_REDRAW_QUESTION").ok(), report: None };
        let started = std::time::Instant::now();
        let (out, run) = vershion::airedraw::redraw(req, std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)));
        let secs = started.elapsed().as_secs_f64();
        // what the agent did, to see how it got there
        let facts = run.observation.as_ref().and_then(|o| o.facts.as_ref());
        let detail = serde_json::json!({"spec": run.spec.as_ref().map(|s| s.id.clone()), "declined": run.declined, "error": run.error, "tries": run.tries,
            "steps": run.steps.iter().map(|s| format!("{}: {}", s.tool, s.summary)).collect::<Vec<_>>(),
            "review": run.review.as_ref().map(|v| serde_json::json!({"matches": v.matches, "problems": v.problems})),
            "topology": facts.map(|f| f["topology"]["status"].clone()), "structure": facts.map(|f| f["structure"].clone()),
            "is_geometry": vershion::airedraw::is_geometry(facts)});
        if let (Some(png), Ok(o)) = (&run.png, vershion::env_var("VERSHION_OUT")) { std::fs::write(o, png).expect("write"); }
        match out {
            vershion::airedraw::Outcome::Fit { spec, note, .. } => println!("{}", serde_json::json!({"outcome": "fit", "figure": spec, "note": note, "seconds": secs, "run": detail})),
            vershion::airedraw::Outcome::NoFit { reason } => println!("{}", serde_json::json!({"outcome": "no_fit", "reason": reason, "seconds": secs, "run": detail})),
            vershion::airedraw::Outcome::Failed { reason } => println!("{}", serde_json::json!({"outcome": "failed", "reason": reason, "seconds": secs, "run": detail})),
            vershion::airedraw::Outcome::OutOfCredits { reason } => println!("{}", serde_json::json!({"outcome": "out_of_credits", "reason": reason, "seconds": secs})),
        }
        return Ok(());
    }
    // Headless one-shot: VERSHION_CROP_REPLAY=<raw reply file> VERSHION_CROP_PAGE=<page png> [VERSHION_CROP_PAGE_NO]
    // VERSHION_OUT=<dir> writes the import's figure crops for that reply (<index>.png) with no model call.
    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(path) = vershion::env_var("VERSHION_CROP_REPLAY") {
        let reply = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {path}: {e}"));
        let page = std::fs::read(vershion::env_var("VERSHION_CROP_PAGE").expect("VERSHION_CROP_PAGE")).expect("page");
        let page_no = vershion::env_var("VERSHION_CROP_PAGE_NO").ok().and_then(|n| n.parse().ok()).unwrap_or(1);
        let dir = std::path::PathBuf::from(vershion::env_var("VERSHION_OUT").expect("VERSHION_OUT"));
        std::fs::create_dir_all(&dir).expect("out dir");
        for (i, label, png) in ditto::source_figure_previews(&reply, &page, page_no) {
            std::fs::write(dir.join(format!("{i}.png")), &png).expect("write");
            println!("{}", serde_json::json!({"index": i, "label": label}));
        }
        return Ok(());
    }
    // Headless one-shot: VERSHION_EXPORT=<exam index> VERSHION_OUT=<dir> writes exam.pdf, exam.docx
    // and key.pdf for that exam of the store (the stem-rendering checks read these).
    if let Ok(i) = vershion::env_var("VERSHION_EXPORT") {
        let dir = std::path::PathBuf::from(vershion::env_var("VERSHION_OUT").expect("VERSHION_OUT"));
        std::fs::create_dir_all(&dir).expect("out dir");
        match examui::headless_export(i.parse().unwrap_or(0), &dir) {
            Ok(()) => println!("exported to {}", dir.display()),
            Err(e) => {
                eprintln!("export failed: {e}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    // Headless one-shot: VERSHION_FIT=<crop.png> runs the figure-fitting loop on one picture.
    if let Ok(png) = vershion::env_var("VERSHION_FIT") {
        let bytes = std::fs::read(&png).unwrap_or_else(|e| panic!("cannot read {png}: {e}"));
        let settings: Settings = store::load_json("settings.json").unwrap_or_default();
        let started=ai::begin_service(&ai::AiCfg::from(&settings),"figure",0).unwrap_or_else(|e|panic!("cannot start figure fitting: {e}"));
        let cfg=started.cfg;
        match figfit::fit(&bytes, "Give the number of bonding and nonbonding electrons for the structure below:", &cfg) {
            Ok(Some(f)) => println!("fit: {} {:?}", f.spec.id, f.spec.params.iter().filter(|(k, _)| *k == "formula" || *k == "preset").collect::<Vec<_>>()),
            Ok(None) => println!("no fit"),
            Err(e) => println!("error: {e}"),
        }
        return Ok(());
    }
    // Headless one-shot: VERSHION_IMPORT_PDF=<file.pdf> [VERSHION_BANK_NAME=..]
    // runs the Import screen's whole AI path (pages -> model -> Ditto parse -> figure crops)
    // and saves the result as a new bank in the store.
    if let Ok(pdf) = vershion::env_var("VERSHION_IMPORT_PDF") {
        import_pdf_headless(&pdf);
        return Ok(());
    }
    // One source document of several already rasterized pages: VERSHION_IMPORT_DOCUMENT=<file listing one page
    // image path per line, in page order> [VERSHION_DOCUMENT_ID=<name>]. Pages are read in order, each with the
    // directions the earlier pages of this document printed; nothing carries into another run.
    if let Ok(list) = vershion::env_var("VERSHION_IMPORT_DOCUMENT") {
        let listing = std::fs::read_to_string(&list).unwrap_or_else(|e| panic!("cannot read {list}: {e}"));
        let pages: Vec<Vec<u8>> = listing.lines().map(str::trim).filter(|l| !l.is_empty()).map(|p| std::fs::read(p).unwrap_or_else(|e| panic!("cannot read {p}: {e}"))).collect();
        let document = vershion::env_var("VERSHION_DOCUMENT_ID").unwrap_or_else(|_| "document".into());
        let converted = read_document_headless(&document, &pages);
        // The worksheet benchmark records even a document with no questions.
        save_converted(converted, Some(&document), BankSave::Normal);
        return Ok(());
    }
    // The same bank creation path for an already rasterized worksheet page.
    if let Ok(image) = vershion::env_var("VERSHION_IMPORT_IMAGE") {
        let bytes = std::fs::read(&image).unwrap_or_else(|e| panic!("cannot read {image}: {e}"));
        import_pages_headless(&[bytes]);
        return Ok(());
    }
    // Headless one-shot: VERSHION_PARSE=<reply text> [VERSHION_PAGE=<page.png> VERSHION_PAGE_NO=<n>]
    // runs the AI-import parser (figures cropped from the page image) and prints
    // {questions, warnings, figures} as JSON; the import test battery scores this.
    if let Ok(path) = vershion::env_var("VERSHION_PARSE") {
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("cannot read {path}: {e}"));
        let text = String::from_utf8_lossy(&bytes).to_string();
        let page = vershion::env_var("VERSHION_PAGE").ok().and_then(|p| std::fs::read(p).ok());
        let page_no = vershion::env_var("VERSHION_PAGE_NO").ok().and_then(|n| n.parse().ok()).unwrap_or(1);
        let res = if ditto::is_ditto(&text) {
            ditto::import_text(&text, page.as_deref(), page_no, "converted")
        } else {
            formats::detect_and_parse(&bytes, &path).map(|doc| ditto::DittoImport { doc, warnings: Vec::new(), figures: 0, items: Vec::new() })
        };
        match res {
            Ok(r) => println!(
                "{}",
                serde_json::json!({"questions": r.doc.questions, "warnings": r.warnings, "figures": r.figures, "items": r.items, "store": store::store_dir_string()})
            ),
            Err(e) => {
                eprintln!("parse failed: {e}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    // Headless one-shot: VERSHION_CONVERT=<file> [VERSHION_HINT="..."] transcribes a
    // photo/scan through the configured provider and prints the Blackboard import text.
    if let Ok(path) = vershion::env_var("VERSHION_CONVERT") {
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("cannot read {path}: {e}"));
        let mime = match path.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "webp" => "image/webp",
            "gif" => "image/gif",
            "pdf" => "application/pdf",
            _ => "",
        };
        let settings: Settings = store::load_json("settings.json").unwrap_or_default();
        let started=ai::begin_service(&ai::AiCfg::from(&settings),"import",1).unwrap_or_else(|e|panic!("cannot start conversion: {e}"));
        let cfg=started.cfg;
        let hint = vershion::env_var("VERSHION_HINT").unwrap_or_default();
        let text = ai::transcribe_checked(&bytes, mime, &cfg.with_step("convert"), &ai::prompt_for(&hint))
            .map(|raw| ai::extract_import_text(&raw));
        match text {
            Ok(t) => println!("{t}"),
            Err(e) => {
                eprintln!("conversion failed: {e}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    // Headless modes...
    if handle_headless() {
        return Ok(());
    }
    // Test hook: VERSHION_WINSIZE=WxH forces the initial inner size (e.g. 860x700).
    let size = vershion::env_var("VERSHION_WINSIZE")
        .ok()
        .and_then(|v| {
            let (w, h) = v.trim().split_once('x')?;
            Some([w.parse::<f32>().ok()?, h.parse::<f32>().ok()?])
        })
        .unwrap_or([1180.0, 780.0]);
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icons/favicon-48x48.png"))
        .expect("bundled verSHion icon is a valid PNG");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("verSHion")
            .with_icon(icon)
            .with_decorations(true)
            .with_inner_size(size)
            .with_min_inner_size([760.0, 520.0]),
        ..Default::default()
    };
    eframe::run_native("verSHion", options, Box::new(|cc| Ok(Box::new(Desktop::new(&cc.egui_ctx)))))
}

/// The document reader may move a whole continuation onto its preceding
/// question. A nonempty bank can also hide a dropped item on the same page.
fn pdf_page_error(c: &ai::Converted) -> Option<&'static str> {
    let reply = ditto::json_object(&c.raw_reply);
    let omitted = reply.as_ref().is_some_and(|raw| {
        ["/report/unconverted", "/bank/report/unconverted"].iter()
            .filter_map(|path| raw.pointer(path))
            .any(|items| !items.as_array().is_some_and(Vec::is_empty))
    });
    if omitted || c.items.iter().any(|item| item.question_index.is_none() && item.merged_into.is_none()) {
        return Some("Some questions could not be converted.");
    }
    if c.doc.questions.is_empty() && c.items.is_empty() && !reply.as_ref().is_some_and(ditto::complete_empty_page) {
        return Some("The reader did not confirm whether this page was empty.");
    }
    None
}

fn import_pdf_headless(pdf: &str) {
    let bytes = std::fs::read(pdf).unwrap_or_else(|e| panic!("cannot read {pdf}: {e}"));
    let pages = platform::render_pdf_pages(&bytes).unwrap_or_else(|e| panic!("{e}"));
    let document = std::path::Path::new(pdf).file_name().and_then(|name| name.to_str()).unwrap_or("PDF");
    let converted = read_document_headless(document, &pages);
    let complete = converted.len() == pages.len() && converted.iter().all(|result| {
        result.as_ref().is_ok_and(|c| pdf_page_error(c).is_none())
    });
    save_converted(converted, Some(document), BankSave::Pdf { complete });
    if !complete {
        // Preserve the PDF hook's failure signal, but save the successful pages
        // and requested trace before the caller retries the failed pages.
        eprintln!("Incomplete PDF import. Check the failed pages, then retry the PDF.");
        std::process::exit(1);
    }
}

fn import_pages_headless(pages: &[Vec<u8>]) {
    let settings: Settings = store::load_json("settings.json").unwrap_or_default();
    let cfg = ai::AiCfg::from(&settings);
    let hint = vershion::env_var("VERSHION_IMPORT_HINT").unwrap_or_default();
    let converted = ai::convert_pages(pages, &hint, &cfg, &|done, total| eprintln!("job: {done}/{total} pages read"));
    save_converted(converted, None, BankSave::Normal);
}

fn read_document_headless(document: &str, pages: &[Vec<u8>]) -> Vec<Result<ai::Converted, String>> {
    let settings: Settings = store::load_json("settings.json").unwrap_or_default();
    let cfg = ai::AiCfg::from(&settings);
    let hint = vershion::env_var("VERSHION_IMPORT_HINT").unwrap_or_default();
    let mut read = ai::convert_documents(&[(document.to_string(), pages.to_vec())], &hint, &cfg, &|done, total| eprintln!("job: {done}/{total} pages read"));
    read.pop().unwrap_or_default()
}

enum BankSave {
    Normal,
    Pdf { complete: bool },
}

fn save_converted(converted: Vec<Result<ai::Converted, String>>, document: Option<&str>, mode: BankSave) {
    let mut questions = Vec::new();
    let mut trace = Vec::new();
    for (i, c) in converted.into_iter().enumerate() {
        let c = match c {
            Ok(c) => c,
            // A document keeps the pages it did read; the failed page is recorded and stays unscored work.
            Err(e) if document.is_some() => {
                eprintln!("page {} failed: {e}", i + 1);
                trace.push(serde_json::json!({"page":i+1,"questions":[],"warnings":[],"document":document,"error":e}));
                continue;
            }
            Err(e) => panic!("page {} failed: {e}", i + 1),
        };
        eprintln!("page {}: {} questions, {} cropped, {} redrawn, notes {:?}", i + 1, c.doc.questions.len(), c.cropped, c.redrawn, c.warnings);
        trace.push(serde_json::json!({"page":i+1,"questions":c.doc.questions,"warnings":c.warnings,"cropped":c.cropped,"redrawn":c.redrawn,"raw_reply":c.raw_reply,"figure_runs":c.figure_runs,"document":document,"items":c.items,"context":c.context,"source_box_review":c.source_box_review,"direction_review":c.direction_review}));
        if matches!(mode, BankSave::Pdf { .. }) && let Some(error) = pdf_page_error(&c) {
            eprintln!("page {} failed: {error}", i + 1);
            trace[i]["error"] = error.into();
        }
        questions.extend(c.doc.questions);
    }
    for q in &mut questions {
        q.points.get_or_insert(1.0);
    }
    let name = vershion::env_var("VERSHION_BANK_NAME").unwrap_or_else(|_| "Imported questions".into());
    let n = questions.len();
    if matches!(mode, BankSave::Normal) || n > 0 {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        match store::keep_crop_sources(questions.iter().map(|q| &q.id)) {
            Ok(k) => eprintln!("crop sources: {k} recorded"),
            Err(e) => eprintln!("crop sources not saved: {e}"),
        }
        if matches!(mode, BankSave::Pdf { complete: false }) {
            // Keep a directly importable recovery file. A retry must neither
            // duplicate a live bank nor replace work the teacher has edited.
            let path = format!("import-recovery/partial-{}.json", model::new_id());
            let bank = serde_json::json!({
                "kind": "test-parrot-question-bank", "version": 1,
                "name": name, "questions": questions,
            });
            store::save_json(&path, &bank).expect("save partial PDF bank");
            eprintln!("Saved {n} questions for recovery in {}/{path}", store::store_dir_string());
        } else {
            let mut st = store::Store::load();
            st.banks.push(model::QuestionBank { id: model::new_id(), name: name.clone(), questions, created: now, modified: now, details: Default::default() });
            store::save_json("banks.json", &st.banks).expect("save imported bank");
            println!("saved bank \"{name}\" with {n} questions to {}", store::store_dir_string());
        }
    } else {
        eprintln!("No questions to save.");
    }
    if let Ok(path) = vershion::env_var("VERSHION_IMPORT_TRACE") {
        std::fs::write(path, serde_json::to_vec_pretty(&serde_json::json!({"pages":trace,"bank_name":name,"questions":n})).expect("serialize import trace")).expect("write import trace");
    }
}
