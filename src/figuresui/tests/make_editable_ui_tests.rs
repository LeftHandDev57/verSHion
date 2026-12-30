//! The question editor's figure picker ("Make editable" and "Insert figure") over the open editor,
//! driven through the real bank screen with egui_kittest: the picker is painted on top, is the
//! modal that takes input, and Esc closes it without closing the editor.
use super::*;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

fn png() -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(60, 40, image::Rgba([200, 40, 40, 255]));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn picker_layer() -> egui::LayerId {
    egui::LayerId::new(egui::Order::Foreground, UiId::new("testparrot_fig_picker"))
}

fn editor_layer() -> egui::LayerId {
    egui::LayerId::new(egui::Order::Foreground, UiId::new("qedit_modal"))
}

/// The bank screen with question 1 (a cropped picture, no figure) open in the editor. `request`
/// (when not 0) asks for the picker on the very frame the editor opens, as the `qedit:B:Q:make`
/// screenshot hook does.
fn bank_with_crop_open(request: u8) -> Harness<'static, crate::App> {
    // stored once: the tests run in parallel, and two writes of the same picture race on its file
    static CROP: std::sync::OnceLock<crate::model::ImageRef> = std::sync::OnceLock::new();
    let img = CROP
        .get_or_init(|| {
            init_store();
            crate::store::put_image(&png()).expect("stored crop")
        })
        .clone();
    let mut q = crate::formats::make_question("Label the triangle.".into(), crate::model::Kind::Short { sample: String::new() });
    q.image = Some(img);
    bank_with_question_open(q, request)
}

/// A scratch store for these tests (the backend is set once per test binary: the first test to set
/// it wins, and every test reads and writes through it).
fn init_store() {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        let tmp = std::env::temp_dir().join(format!("vs-make-editable-{}", std::process::id()));
        crate::store::init(Box::new(crate::store::FsBackend::new(tmp)));
    });
}

/// The bank screen with `q` (the bank's only question) open in the editor.
fn bank_with_question_open(q: crate::model::Question, request: u8) -> Harness<'static, crate::App> {
    let mut app = crate::App::new_from(&egui::Context::default());
    app.store = Default::default();
    app.store.banks.push(crate::model::QuestionBank {
        id: "b".into(),
        name: "B".into(),
        questions: vec![q.clone()],
        created: 1,
        modified: 1,
        details: Default::default(),
    });
    app.screen = crate::app::Screen::BankEdit("b".into());
    app.qedit = Some(crate::qedit::Draft::from_question("b".into(), &q));
    let mut first = true;
    // As `figuresui::ui_test`: the question editor's rich stem field has no accessible name yet (egui 0.37's
    // kittest checks every widget), which these tests do not exercise.
    let mut h = Harness::builder().with_size(egui::vec2(1280.0, 900.0)).with_step_dt(0.01).with_accessibility_check(false).build_ui_state(
        move |ui, app: &mut crate::App| {
            if std::mem::take(&mut first) {
                theme::setup(ui.ctx());
                if request != 0 {
                    request_on(ui.ctx(), request);
                }
                ui.ctx().request_repaint();
                return;
            }
            app.draw_bank_edit(ui);
        },
        app,
    );
    settle(&mut h);
    h
}

fn request_on(ctx: &egui::Context, what: u8) {
    request(ctx, what);
}

fn settle(h: &mut Harness<'_, crate::App>) {
    for _ in 0..8 {
        h.step();
    }
}

/// A real pointer click (move, press, release) at `p`: it goes through egui's hit testing, so it
/// lands on whichever layer is on top there.
fn click_at(h: &mut Harness<'_, crate::App>, p: egui::Pos2) {
    h.event(egui::Event::PointerMoved(p));
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
        h.step();
    }
    settle(h);
}

fn press(h: &mut Harness<'_, crate::App>, key: egui::Key) {
    for pressed in [true, false] {
        h.event(egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Default::default() });
    }
    h.step();
    settle(h);
}

/// The picker is the top-most layer, the top modal, and what a point covered by both modals hits.
fn assert_picker_on_top(h: &Harness<'_, crate::App>, how: &str) {
    let order: Vec<egui::LayerId> = h.ctx.memory(|m| m.layer_ids().collect());
    let at = |l: egui::LayerId| order.iter().position(|x| *x == l);
    let (p, e) = (at(picker_layer()), at(editor_layer()));
    assert!(p.is_some() && e.is_some(), "{how}: both modals are drawn ({p:?}, {e:?})");
    assert!(p > e, "{how}: the picker is painted over the editor (picker {p:?}, editor {e:?})");
    let top_foreground = order.iter().rev().find(|l| l.order == egui::Order::Foreground).copied();
    assert_eq!(top_foreground, Some(picker_layer()), "{how}: nothing else in the foreground covers the picker");
    assert_eq!(h.ctx.memory(|m| m.top_modal_layer()), Some(picker_layer()), "{how}: the picker is the modal taking input");
    // the middle of the window is inside both modals
    assert_eq!(h.ctx.layer_id_at(egui::pos2(640.0, 450.0)), Some(picker_layer()), "{how}: a click in the middle hits the picker");
}

/// Clicking "Make editable" on a crop opens the picker in make-editable mode on top of the editor:
/// it takes pointer clicks and typing, and Esc closes it while the editor stays open.
#[test]
fn make_editable_opens_the_picker_on_top_of_the_editor_and_it_takes_input() {
    let mut h = bank_with_crop_open(0);
    assert!(h.state().qedit.is_some(), "the editor is open");
    assert!(h.state().figs.picker.is_none());
    let button = h.get_by_role_and_label(Role::Button, "Make editable").rect().center();
    click_at(&mut h, button);
    assert!(h.state().figs.picker.is_some(), "the picker opened");
    assert!(h.state().figs.picker_ref.is_some(), "in make-editable mode");
    assert!(h.query_by_label("Original").is_some(), "the crop is shown as the reference");
    assert_picker_on_top(&h, "make editable");
    let original = h.get_by_label("Original").rect().center();
    assert_eq!(h.ctx.layer_id_at(original), Some(picker_layer()), "the reference is in the picker");
    // the editor's stem had the keyboard: once the picker is open, typing no longer reaches it
    let stem_before = h.state().qedit.as_ref().unwrap().stem.clone();
    h.event(egui::Event::Text("zz".into()));
    settle(&mut h);
    assert_eq!(h.state().qedit.as_ref().unwrap().stem, stem_before, "typing over the picker leaves the hidden stem alone");

    // a pointer click and typing reach the picker's search field (left of Open link, same row)
    let link = h.get_by_role_and_label(Role::Button, "Open link\u{2026}").rect();
    let search = h
        .get_all_by_role(Role::TextInput)
        .map(|n| n.rect())
        .filter(|r| r.right() <= link.left() + 1.0 && (r.center().y - link.center().y).abs() < 12.0)
        .max_by(|a, b| a.right().total_cmp(&b.right()))
        .expect("the picker's search field");
    click_at(&mut h, search.center());
    h.event(egui::Event::Text("tri".into()));
    settle(&mut h);
    assert_eq!(h.state().figs.picker.as_ref().map(|w| w.search.as_str()), Some("tri"), "typing goes to the picker");
    assert_eq!(h.state().qedit.as_ref().unwrap().stem, stem_before, "and not into the editor's stem");

    // Esc closes the picker, not the editor under it
    press(&mut h, egui::Key::Escape);
    assert!(h.state().figs.picker.is_none(), "Esc closed the picker");
    assert!(h.state().figs.picker_ref.is_none());
    assert!(h.state().qedit.is_some(), "the editor stays open");
    let d = h.state().qedit.as_ref().unwrap();
    assert!(d.image.is_some() && d.figure.is_none(), "nothing replaced the crop");

    // opened again, its buttons take pointer clicks
    let button = h.get_by_role_and_label(Role::Button, "Make editable").rect().center();
    click_at(&mut h, button);
    assert!(h.state().figs.picker_ref.is_some(), "make-editable mode again");
    assert_picker_on_top(&h, "reopened");
    let link = h.get_by_role_and_label(Role::Button, "Open link\u{2026}").rect().center();
    click_at(&mut h, link);
    assert!(h.state().figs.picker.as_ref().is_some_and(|w| w.link_open), "the picker's Open link button took the click");
    assert!(h.state().qedit.is_some());
}

/// The picker asked for on the very frame the editor opens (the screenshot hook's path: the editor
/// first draws a frame later) still ends up on top, for both modes.
#[test]
fn a_picker_requested_as_the_editor_opens_still_ends_up_on_top() {
    for (req, title) in [(REQ_MAKE_EDITABLE, "Make editable"), (REQ_INSERT, "Insert figure")] {
        let mut h = bank_with_crop_open(req);
        settle(&mut h);
        assert!(h.state().figs.picker.is_some(), "{title}: the picker opened");
        assert_eq!(h.state().figs.picker_ref.is_some(), req == REQ_MAKE_EDITABLE, "{title}: mode");
        assert!(h.query_by_role_and_label(Role::Label, title).is_some(), "{title}: the title shows");
        assert_picker_on_top(&h, title);
    }
}

/// The browser header at `w` points wide: the tab chips' rects and the tools' (search, Open link,
/// Import) rects.
fn header_rects(w: f32, modal: bool) -> (Vec<egui::Rect>, Vec<egui::Rect>) {
    let mut first = true;
    let mut h = Harness::builder().with_size(egui::vec2(w, 800.0)).build_ui_state(
        move |ui, ws: &mut Workspace| {
            if std::mem::take(&mut first) {
                theme::setup(ui.ctx());
                ui.ctx().request_repaint();
                return;
            }
            ws.show(ui);
        },
        Workspace::new(modal),
    );
    for _ in 0..4 {
        h.step();
    }
    let has = |s: Subject| reg().iter().any(|d| figures::listed_under(d, s));
    let names: Vec<&str> = std::iter::once("All")
        .chain(figures::Group::ALL.into_iter().filter(|g| g.subjects().iter().any(|s| has(*s))).map(|g| g.name()))
        .collect();
    let chips = names.iter().map(|n| h.get_by_role_and_label(Role::Button, n).rect()).collect();
    let mut tools: Vec<egui::Rect> = ["Open link\u{2026}", "Import SVG/PNG\u{2026}"]
        .iter()
        .map(|n| h.get_by_role_and_label(Role::Button, n).rect())
        .collect();
    tools.extend(h.get_all_by_role(Role::TextInput).map(|n| n.rect()));
    (chips, tools)
}

/// The tab chips never run under the search field or the Open link / Import buttons, at any width
/// (the picker modal, the picker beside the Make editable reference, the full Figures screen);
/// with room to spare the tools stay on the tabs' row, as before.
#[test]
fn the_browser_header_chips_never_run_under_its_tools() {
    for modal in [true, false] {
        for w in (560..=1600).step_by(40) {
            let (chips, tools) = header_rects(w as f32, modal);
            assert_eq!(tools.len(), 3, "w {w}: search, Open link and Import are all there");
            for t in &tools {
                assert!(t.right() <= w as f32 + 0.5 && t.left() >= -0.5, "w {w}: a tool {t:?} is off the window");
                for c in &chips {
                    assert!(!c.intersects(*t), "w {w} modal {modal}: chip {c:?} runs under tool {t:?}");
                }
            }
        }
        // wide: one row, as it always was
        let (chips, tools) = header_rects(1600.0, modal);
        for t in &tools {
            assert!((t.center().y - chips[0].center().y).abs() < 6.0, "modal {modal}: the tools share the tabs' row when it has room");
        }
    }
}


/// A 600 x 800 page: a figure (a filled block) whose crop missed the bar sticking out to its right.
fn crop_page() -> Vec<u8> {
    let mut img = image::RgbaImage::from_pixel(600, 800, image::Rgba([255, 255, 255, 255]));
    for y in 200..350 {
        for x in 100..300 {
            img.put_pixel(x, y, image::Rgba([20, 20, 20, 255]));
        }
    }
    for y in 260..280 {
        for x in 300..380 {
            img.put_pixel(x, y, image::Rgba([20, 20, 20, 255]));
        }
    }
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(img).write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

/// Adjust crop opens over the editor; dragging the crop's right edge out and choosing "Use this
/// crop" re-cuts a wider picture from the stored page, and Save records the wider rectangle.
#[test]
fn adjust_crop_drags_an_edge_and_recuts_the_picture_from_the_page() {
    init_store();
    let page_bytes = crop_page();
    let page = crate::store::put_image(&page_bytes).expect("stored page");
    let rect = [96u32, 196, 304, 354];
    let decoded = image::load_from_memory(&page_bytes).unwrap();
    let mut crop_png = Vec::new();
    decoded.crop_imm(rect[0], rect[1], rect[2] - rect[0], rect[3] - rect[1]).write_to(&mut std::io::Cursor::new(&mut crop_png), image::ImageFormat::Png).unwrap();
    let crop = crate::store::put_image(&crop_png).expect("stored crop");
    let mut q = crate::formats::make_question("Describe the block.".into(), crate::model::Kind::Short { sample: String::new() });
    q.image = Some(crop.clone());
    let qid = q.id.clone();
    crate::store::set_crop_source(&qid, Some(&crate::store::CropSource { page: page.clone(), rect, crop: crop.file.clone() })).unwrap();
    let mut h = bank_with_question_open(q, 0);
    assert!(h.state().qedit.as_ref().is_some_and(|d| d.can_adjust_crop()), "the draft knows its crop source");

    let button = h.get_by_role_and_label(Role::Button, "Adjust crop").rect().center();
    click_at(&mut h, button);
    assert!(h.state().crop_adjust.is_some(), "the modal opened");
    let modal = egui::LayerId::new(egui::Order::Foreground, UiId::new(crate::cropadjust::MODAL_ID));
    assert_eq!(h.ctx.memory(|m| m.top_modal_layer()), Some(modal), "over the editor, taking input");
    let order: Vec<egui::LayerId> = h.ctx.memory(|m| m.layer_ids().collect());
    assert!(order.iter().position(|l| *l == modal) > order.iter().position(|l| *l == editor_layer()), "painted over the editor");

    // drag the right edge 60 points to the right
    let st = h.state().crop_adjust.as_ref().unwrap();
    let size = egui::vec2(page.width as f32, page.height as f32);
    let on_screen = crate::cropadjust::to_view(st.view, size, st.rect);
    let from = egui::pos2(on_screen.right(), on_screen.center().y);
    h.event(egui::Event::PointerMoved(from));
    h.step();
    h.event(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
    h.step();
    for k in 1..=6 {
        h.event(egui::Event::PointerMoved(from + egui::vec2(10.0 * k as f32, 0.0)));
        h.step();
    }
    h.event(egui::Event::PointerButton { pos: from + egui::vec2(60.0, 0.0), button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
    settle(&mut h);
    let moved = h.state().crop_adjust.as_ref().expect("still open after the drag").rect;
    assert!(moved[2] > rect[2] as f32 + 20.0, "the right edge moved out: {moved:?}");
    assert_eq!([moved[0], moved[1], moved[3]], [rect[0] as f32, rect[1] as f32, rect[3] as f32], "only the right edge moved");

    let use_it = h.get_by_role_and_label(Role::Button, "Use this crop").rect().center();
    click_at(&mut h, use_it);
    assert!(h.state().crop_adjust.is_none(), "the modal closed");
    let d = h.state().qedit.as_ref().expect("the editor stays open");
    let img = d.image.as_ref().unwrap();
    assert_ne!(img.file, crop.file, "the draft's picture is the new crop");
    assert!(img.width > crop.width + 20, "and wider ({} against {})", img.width, crop.width);
    let src = d.crop_source.as_ref().unwrap();
    assert!(src.rect[2] > rect[2] + 20 && src.crop == img.file, "the draft's source follows: {src:?}");
    assert_eq!(src.rect[2] - src.rect[0], img.width, "the rectangle is the picture's");

    // Save writes the grown rectangle to the side table
    let save = h.get_by_role_and_label(Role::Button, "Save").rect().center();
    click_at(&mut h, save);
    assert!(h.state().qedit.is_none(), "saved and closed");
    let stored = crate::store::crop_source(&qid).expect("stored source");
    assert!(stored.rect[2] > rect[2] + 20, "the stored rectangle grew: {:?}", stored.rect);
    assert_eq!(h.state().store.banks[0].questions[0].image.as_ref().unwrap().file, stored.crop);
}

/// Writes a small store with one bank question whose figure has a crop source, for screenshots:
/// `VERSHION_FIXTURE_STORE=<dir> cargo test --release --lib -- --ignored write_crop_fixture_store`.
#[test]
#[ignore]
fn write_crop_fixture_store() {
    let dir = std::env::var("VERSHION_FIXTURE_STORE").expect("VERSHION_FIXTURE_STORE=<dir>");
    use crate::store::Backend;
    let b = crate::store::FsBackend::new(&dir);
    let page_bytes = crop_page();
    let page = crate::store::put_image_in(&b, &page_bytes).unwrap();
    let rect = [96u32, 196, 304, 354];
    let decoded = image::load_from_memory(&page_bytes).unwrap();
    let mut crop_png = Vec::new();
    decoded.crop_imm(rect[0], rect[1], rect[2] - rect[0], rect[3] - rect[1]).write_to(&mut std::io::Cursor::new(&mut crop_png), image::ImageFormat::Png).unwrap();
    let crop = crate::store::put_image_in(&b, &crop_png).unwrap();
    let mut q = crate::formats::make_question("Describe the block and the bar beside it.".into(), crate::model::Kind::Short { sample: String::new() });
    q.image = Some(crop.clone());
    crate::store::set_crop_source_in(&b, &q.id, Some(&crate::store::CropSource { page, rect, crop: crop.file })).unwrap();
    let bank = crate::model::QuestionBank { id: "fixture".into(), name: "Crop fixture".into(), questions: vec![q], created: 1, modified: 1, details: Default::default() };
    b.write_doc("banks.json", &serde_json::to_vec(&vec![bank]).unwrap()).unwrap();
}

/// Prints what each page in `VERSHION_MEASURE_PAGES` (paths split like PATH) costs as a stored
/// page (lossless WebP, as `put_image` keeps it):
/// `cargo test --release --lib -- --ignored measure_stored_page_sizes --nocapture`.
#[test]
#[ignore]
fn measure_stored_page_sizes() {
    let paths = std::env::var_os("VERSHION_MEASURE_PAGES").expect("VERSHION_MEASURE_PAGES=<a:b:c>");
    for p in std::env::split_paths(&paths) {
        let bytes = std::fs::read(&p).unwrap();
        let stored = crate::store::prepare_image(&bytes).unwrap();
        println!("page {}: source {} bytes, stored {}x{} {} bytes", p.display(), bytes.len(), stored.width, stored.height, stored.bytes.len());
    }
}

/// "Make editable with AI" with a stand-in for the model: the warning comes first; Continue runs in
/// the background (progress shown, Cancel stops the runner); a no fit offers "Request this figure",
/// which keeps a request; a fit shows beside the original, Discard keeps the crop, and "Use this
/// figure" replaces it while keeping the crop as the original.
#[test]
fn make_editable_with_ai_warns_runs_in_the_background_and_uses_or_discards() {
    use crate::airedraw::{Flow, Outcome, Runner};
    use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}, mpsc};
    let mut h = bank_with_crop_open(0);
    let (tx, rx) = mpsc::channel::<Outcome>();
    let rx = Arc::new(Mutex::new(rx));
    let answered: Runner = Arc::new(move |_req, _cancel| rx.lock().unwrap().recv().unwrap_or(Outcome::NoFit { reason: "closed".into() }));
    h.state_mut().ai_redraw.runner = Some(answered.clone());
    // This scenario exercises the own-key confirmation without a saved key.
    h.state_mut().ai_redraw.route_override = Some(crate::airedraw::RouteKind::OwnKey);
    settle(&mut h);
    let crop = h.state().qedit.as_ref().unwrap().image.clone().unwrap();
    let modal = egui::LayerId::new(egui::Order::Foreground, UiId::new(crate::airedraw::MODAL_ID));
    let flow = |h: &Harness<'_, crate::App>| match &h.state().ai_redraw.flow {
        None => "none",
        Some(Flow::Confirm) => "confirm",
        Some(Flow::Running(_)) => "running",
        Some(Flow::Fit { .. }) => "fit",
        Some(Flow::NoFit { discarded: false, .. }) => "nofit",
        Some(Flow::NoFit { discarded: true, .. }) => "discarded",
        Some(Flow::Request { .. }) => "request",
        Some(Flow::Requested { .. }) => "requested",
        Some(Flow::Failed { .. }) => "failed",
        Some(Flow::OutOfCredits { .. }) => "out_of_credits",
    };
    // the button of that name inside the AI modal: the editor under it has its own Cancel, and its
    // widgets can lie inside the modal's rectangle too; the modal draws after it, so its are last
    let press_button = |h: &mut Harness<'_, crate::App>, label: &str| {
        let area = h.ctx.memory(|m| m.area_rect(modal.id)).expect("the modal is open");
        let at = h.query_all_by_role_and_label(Role::Button, label).map(|n| n.rect()).filter(|r| area.contains_rect(*r)).last()
            .unwrap_or_else(|| panic!("no {label} button in the modal")).center();
        click_at(h, at);
    };
    let open_and_continue = |h: &mut Harness<'_, crate::App>| {
        let at = h.get_by_role_and_label(Role::Button, "Make editable with AI").rect().center();
        click_at(h, at);
        assert_eq!(flow(h), "confirm", "the warning comes first");
        assert!(h.query_by_label(crate::airedraw::WARNING).is_some(), "with the warning text");
        assert_eq!(h.ctx.memory(|m| m.top_modal_layer()), Some(modal), "over the editor");
        press_button(h, "Continue");
        assert_eq!(flow(h), "running");
        assert!(h.query_by_label_contains("Drawing the figure").is_some(), "progress is shown");
    };
    let wait_for = |h: &mut Harness<'_, crate::App>, want: &str| {
        for _ in 0..300 {
            h.step();
            if flow(h) == want { return; }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("never reached {want}, at {}", flow(h));
    };

    // 1. no fit: the crop stays; a request can be asked for
    open_and_continue(&mut h);
    tx.send(Outcome::NoFit { reason: "No figure in the catalog fits this picture.".into() }).unwrap();
    wait_for(&mut h, "nofit");
    settle(&mut h);
    assert!(h.query_by_label("No figure in the catalog fits.").is_some());
    assert!(h.query_by_role_and_label(Role::Button, &crate::airedraw::strong_label(5)).is_none(), "no stronger model on the own key");
    press_button(&mut h, "Close");
    assert_eq!(flow(&h), "none");

    // 1b. an error is not a no fit: "couldn't finish", Try again, and no Request this figure
    open_and_continue(&mut h);
    tx.send(Outcome::Failed { reason: "The AI answered 502: bad gateway".into() }).unwrap();
    wait_for(&mut h, "failed");
    settle(&mut h);
    assert!(h.query_by_label("The AI couldn't finish.").is_some());
    assert!(h.query_by_label("No figure in the catalog fits.").is_none());
    assert!(h.query_by_role_and_label(Role::Button, "Request this figure").is_none());
    press_button(&mut h, "Try again");
    assert_eq!(flow(&h), "running", "Try again runs it again");
    tx.send(Outcome::NoFit { reason: "No figure in the catalog fits this picture.".into() }).unwrap();
    wait_for(&mut h, "nofit");
    settle(&mut h);
    press_button(&mut h, "Close");

    // 2. a fit, discarded: the crop stays; Request this figure keeps a request with the note
    open_and_continue(&mut h);
    let (spec, png) = crate::figure_agent::render_png("scatterplot", &serde_json::json!({})).unwrap();
    tx.send(Outcome::Fit { spec: spec.clone(), png: png.clone(), note: "A scatter plot.".into() }).unwrap();
    wait_for(&mut h, "fit");
    settle(&mut h);
    assert!(h.query_by_label("AI figure: scatterplot").is_some(), "the figure beside the original");
    assert!(h.query_by_label("Original").is_some());
    assert!(h.query_by_label(crate::airedraw::WARNING).is_some(), "the warning again, small");
    press_button(&mut h, "Discard");
    assert_eq!(flow(&h), "discarded");
    assert_eq!(h.state().qedit.as_ref().unwrap().image.as_ref().unwrap().file, crop.file, "Discard keeps the crop");
    press_button(&mut h, "Request this figure");
    assert_eq!(flow(&h), "request");
    let area = h.ctx.memory(|m| m.area_rect(modal.id)).unwrap();
    // focused through its accessible name (a click on its centre landed on the hint under egui 0.37)
    h.query_all_by_role_and_label(Role::MultilineTextInput, "Request this figure").filter(|n| area.contains_rect(n.rect())).last().expect("the note field").focus();
    h.step();
    let focused = h.query_all_by_role_and_label(Role::MultilineTextInput, "Request this figure").any(|n| n.is_focused());
    assert!(focused, "the note field has the focus");
    h.event(egui::Event::Text("plot with a trend line".into()));
    settle(&mut h);
    press_button(&mut h, "Send request");
    assert_eq!(flow(&h), "requested");
    let qid = h.state().qedit.as_ref().unwrap().qid.clone();
    let kept = crate::store::with_backend(|b| crate::store::load_figure_requests_in(b));
    assert!(kept.values().any(|r| r.question == qid && r.note == "plot with a trend line" && r.crop.file == crop.file), "the request is kept: {kept:?}");
    press_button(&mut h, "Close");

    // 3. Cancel while it runs stops the runner and keeps the crop
    let cancelled = Arc::new(AtomicBool::new(false));
    let seen = cancelled.clone();
    h.state_mut().ai_redraw.runner = Some(Arc::new(move |_req, cancel: Arc<AtomicBool>| {
        for _ in 0..2000 {
            if cancel.load(Ordering::Relaxed) { seen.store(true, Ordering::Relaxed); break; }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        Outcome::NoFit { reason: "Cancelled.".into() }
    }));
    open_and_continue(&mut h);
    press_button(&mut h, "Cancel");
    assert_eq!(flow(&h), "none");
    for _ in 0..500 {
        if cancelled.load(Ordering::Relaxed) { break; }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(cancelled.load(Ordering::Relaxed), "the runner was told to stop");

    // 4. Use this figure: the figure replaces the crop, the crop is the original, Edit figure follows
    h.state_mut().ai_redraw.runner = Some(answered);
    open_and_continue(&mut h);
    tx.send(Outcome::Fit { spec: spec.clone(), png, note: String::new() }).unwrap();
    wait_for(&mut h, "fit");
    settle(&mut h);
    press_button(&mut h, "Use this figure");
    assert_eq!(flow(&h), "none");
    let d = h.state().qedit.as_ref().unwrap();
    assert_eq!(d.figure.as_ref().map(|f| f.id.as_str()), Some("scatterplot"));
    assert_ne!(d.image.as_ref().unwrap().file, crop.file);
    assert_eq!(d.original_image.as_ref().map(|i| i.file.as_str()), Some(crop.file.as_str()), "the crop is kept as the original");
    assert!(d.can_restore_original());
    assert!(h.query_by_role_and_label(Role::Button, "Edit figure").is_some());
    assert!(h.query_by_role_and_label(Role::Button, "Back to original").is_some());
    assert!(h.query_by_role_and_label(Role::Button, "Make editable with AI").is_none(), "a figure is edited, not redrawn");
}


/// On the account route the buttons carry their price, the warning says a no fit costs nothing, and
/// "Try a stronger model · 5 credits" follows a no fit or a discard (never a failure to finish, and
/// not after the stronger model itself), running the stronger service.
#[test]
fn the_account_route_prices_its_buttons_and_offers_a_stronger_model_after_a_no_fit_or_discard() {
    use crate::airedraw::{Flow, Outcome, RouteKind, Runner};
    use std::sync::{Arc, Mutex, mpsc};
    let mut h = bank_with_crop_open(0);
    let (tx, rx) = mpsc::channel::<Outcome>();
    let rx = Arc::new(Mutex::new(rx));
    let asked: Arc<Mutex<Vec<bool>>> = Arc::default();
    let seen = asked.clone();
    let runner: Runner = Arc::new(move |req, _cancel| {
        seen.lock().unwrap().push(req.strong);
        rx.lock().unwrap().recv().unwrap_or(Outcome::NoFit { reason: "closed".into() })
    });
    h.state_mut().ai_redraw.runner = Some(runner);
    h.state_mut().ai_redraw.route_override = Some(RouteKind::Account);
    settle(&mut h);
    let modal = egui::LayerId::new(egui::Order::Foreground, UiId::new(crate::airedraw::MODAL_ID));
    let stage = |h: &Harness<'_, crate::App>| match &h.state().ai_redraw.flow {
        None => "none",
        Some(Flow::Confirm) => "confirm",
        Some(Flow::Running(_)) => "running",
        Some(Flow::Fit { .. }) => "fit",
        Some(Flow::NoFit { discarded: false, .. }) => "nofit",
        Some(Flow::NoFit { discarded: true, .. }) => "discarded",
        Some(Flow::Failed { .. }) => "failed",
        Some(_) => "other",
    };
    let press = |h: &mut Harness<'_, crate::App>, label: &str| {
        let area = h.ctx.memory(|m| m.area_rect(modal.id)).expect("the modal is open");
        let at = h.query_all_by_role_and_label(Role::Button, label).map(|n| n.rect()).filter(|r| area.contains_rect(*r)).last()
            .unwrap_or_else(|| panic!("no {label} button in the modal")).center();
        click_at(h, at);
    };
    let wait = |h: &mut Harness<'_, crate::App>, want: &str| {
        for _ in 0..300 {
            h.step();
            if stage(h) == want { settle(h); return; }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("never reached {want}, at {}", stage(h));
    };
    let strong = crate::airedraw::strong_label(5);
    assert_eq!(strong, "Try a stronger model · 5 credits");
    let start = |h: &mut Harness<'_, crate::App>| {
        assert!(h.query_by_role_and_label(Role::Button, "Make editable with AI").is_none(), "the plain label is the own key's");
        let at = h.get_by_role_and_label(Role::Button, "Make editable with AI · 2 credits").rect().center();
        click_at(h, at);
        assert_eq!(stage(h), "confirm");
        assert!(h.query_by_label_contains(crate::airedraw::NO_CHARGE).is_some(), "the warning says a no fit costs nothing");
        assert!(h.query_by_label(crate::airedraw::WARNING).is_some());
        press(h, "Continue · 2 credits");
        assert_eq!(stage(h), "running");
    };

    // a no fit offers the stronger model, which runs the strong service; after it, no third offer
    start(&mut h);
    tx.send(Outcome::NoFit { reason: "No figure in the catalog fits this picture.".into() }).unwrap();
    wait(&mut h, "nofit");
    assert!(h.query_by_role_and_label(Role::Button, &strong).is_some());
    press(&mut h, &strong);
    assert_eq!(stage(&h), "running");
    assert!(h.state().ai_redraw.strong);
    assert!(h.query_by_label_contains("stronger model").is_some(), "progress names the stronger model");
    tx.send(Outcome::NoFit { reason: "No figure in the catalog fits this picture.".into() }).unwrap();
    wait(&mut h, "nofit");
    assert!(h.query_by_role_and_label(Role::Button, &strong).is_none(), "not after the stronger model itself");
    assert_eq!(*asked.lock().unwrap(), [false, true], "the second run was the strong service");
    press(&mut h, "Close");

    // a failure to finish: Try again, no stronger model
    start(&mut h);
    tx.send(Outcome::Failed { reason: "The AI answered 502".into() }).unwrap();
    wait(&mut h, "failed");
    assert!(h.query_by_role_and_label(Role::Button, &strong).is_none());
    assert!(h.query_by_role_and_label(Role::Button, "Try again").is_some());
    press(&mut h, "Close");

    // a fit, discarded: the stronger model is offered
    start(&mut h);
    let (spec, png) = crate::figure_agent::render_png("scatterplot", &serde_json::json!({})).unwrap();
    tx.send(Outcome::Fit { spec, png, note: String::new() }).unwrap();
    wait(&mut h, "fit");
    assert!(h.query_by_role_and_label(Role::Button, &strong).is_none(), "not beside a fit");
    press(&mut h, "Discard");
    assert_eq!(stage(&h), "discarded");
    assert!(h.query_by_role_and_label(Role::Button, &strong).is_some(), "after a discard");
    press(&mut h, "Close");
    assert!(!h.state().ai_redraw.strong);
}

/// The buttons price themselves from the server's price list (here 3 and 6 credits), and an
/// out-of-credits refusal shows its own view: the owner's message, Buy credits, and "Make it
/// editable by hand", which opens the Make editable workspace. No stronger model, no Try again.
#[test]
fn out_of_credits_offers_credits_or_the_hand_and_the_prices_come_from_the_server() {
    use crate::airedraw::{Flow, Outcome, RouteKind, Runner};
    use std::sync::{Arc, Mutex, mpsc};
    let mut h = bank_with_crop_open(0);
    let (tx, rx) = mpsc::channel::<Outcome>();
    let rx = Arc::new(Mutex::new(rx));
    let runner: Runner = Arc::new(move |_req, _cancel| rx.lock().unwrap().recv().unwrap_or(Outcome::NoFit { reason: "closed".into() }));
    h.state_mut().ai_redraw.runner = Some(runner);
    h.state_mut().ai_redraw.route_override = Some(RouteKind::Account);
    h.state_mut().account.model.credits = Some(crate::share::api::Credits::Counted {
        purchased: 0, left: 0, allowance: 0, free: None, import_per_page: Some(1), figure_credits: Some(3), strong_credits: Some(6), detail: None,
    });
    settle(&mut h);
    let modal = egui::LayerId::new(egui::Order::Foreground, UiId::new(crate::airedraw::MODAL_ID));
    let press = |h: &mut Harness<'_, crate::App>, label: &str| {
        let area = h.ctx.memory(|m| m.area_rect(modal.id)).expect("the modal is open");
        let at = h.query_all_by_role_and_label(Role::Button, label).map(|n| n.rect()).filter(|r| area.contains_rect(*r)).last()
            .unwrap_or_else(|| panic!("no {label} button in the modal")).center();
        click_at(h, at);
    };
    let wait = |h: &mut Harness<'_, crate::App>, want: fn(&Option<Flow>) -> bool| {
        for _ in 0..300 {
            h.step();
            if want(&h.state().ai_redraw.flow) { settle(h); return; }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("the view never came");
    };
    let start = |h: &mut Harness<'_, crate::App>| {
        let at = h.get_by_role_and_label(Role::Button, "Make editable with AI · 3 credits").rect().center();
        click_at(h, at);
        press(h, "Continue · 3 credits");
    };

    // the server's prices on every label: the stronger model at 6
    start(&mut h);
    tx.send(Outcome::NoFit { reason: "No figure in the catalog fits this picture.".into() }).unwrap();
    wait(&mut h, |f| matches!(f, Some(Flow::NoFit { .. })));
    assert!(h.query_by_role_and_label(Role::Button, "Try a stronger model · 6 credits").is_some());
    press(&mut h, "Close");

    // out of credits: its own view
    start(&mut h);
    tx.send(Outcome::OutOfCredits { reason: format!("{} This needs 3 credits; you have 0 first-month, 0 plan and 0 pack credits left.", vershion_ai_core::OUT_OF_CREDITS) }).unwrap();
    wait(&mut h, |f| matches!(f, Some(Flow::OutOfCredits { .. })));
    assert!(h.query_by_label(vershion_ai_core::OUT_OF_CREDITS).is_some());
    assert!(h.query_by_label(crate::airedraw::BUY_OR_BY_HAND).is_some());
    assert!(h.query_by_label_contains("This needs 3 credits").is_some(), "what is missing");
    assert!(h.query_by_label("The AI couldn't finish.").is_none());
    assert!(h.query_by_role_and_label(Role::Button, "Buy credits").is_some());
    assert!(h.query_by_role_and_label(Role::Button, "Try again").is_none());
    assert!(h.query_by_role_and_label(Role::Button, "Try a stronger model · 6 credits").is_none());
    press(&mut h, "Make it editable by hand");
    assert!(h.state().ai_redraw.flow.is_none());
    assert!(h.state().figs.picker.is_some() && h.state().figs.picker_ref.is_some(), "the Make editable workspace opened");

    // Buy credits: the Account panel, with the unsaved question kept and opened again with its bank
    h.state_mut().figs.picker = None;
    h.state_mut().figs.picker_ref = None;
    h.state_mut().qedit.as_mut().unwrap().stem = "An unsaved edit of the stem.".into();
    start(&mut h);
    tx.send(Outcome::OutOfCredits { reason: vershion_ai_core::OUT_OF_CREDITS.into() }).unwrap();
    wait(&mut h, |f| matches!(f, Some(Flow::OutOfCredits { .. })));
    let area = h.ctx.memory(|m| m.area_rect(modal.id)).unwrap();
    let buy = h.query_all_by_role_and_label(Role::Button, "Buy credits").map(|n| n.rect()).filter(|r| area.contains_rect(*r)).last().unwrap().center();
    h.event(egui::Event::PointerMoved(buy));
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: buy, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
        h.step();
    }
    assert!(matches!(h.state().screen, crate::Screen::Account), "the Account panel");
    assert!(h.state().ai_redraw.flow.is_none());
    assert!(h.state().qedit.is_none() && h.state().parked_drafts.iter().any(|d| d.stem == "An unsaved edit of the stem."), "the question is set aside, not dropped");
    // the teacher goes back to the bank
    h.state_mut().screen = crate::Screen::BankEdit("b".into());
    settle(&mut h);
    assert!(h.state().parked_drafts.is_empty(), "the draft came back with its bank");
    assert_eq!(h.state().qedit.as_ref().map(|d| d.stem.as_str()), Some("An unsaved edit of the stem."), "unsaved edits kept");
}

/// Review findings 3 and 7. On the account route the server hears "fit" only for a fit the editor shows;
/// a run cancelled, or dropped because the question changed under it, is reported "failed" whatever it
/// made. And "Try again" after the stronger model failed runs the stronger model again.
#[test]
fn the_server_hears_fit_only_for_a_fit_shown_and_try_again_keeps_the_stronger_model() {
    use crate::airedraw::{Flow, Outcome, Request, RouteKind, Runner};
    use std::sync::{Arc, Mutex, mpsc};
    let mut h = bank_with_crop_open(0);
    let (tx, rx) = mpsc::channel::<Outcome>();
    let rx = Arc::new(Mutex::new(rx));
    let asked: Arc<Mutex<Vec<bool>>> = Arc::default();
    let reports: Arc<Mutex<Vec<&'static str>>> = Arc::default();
    let (seen, heard) = (asked.clone(), reports.clone());
    // as the real runner does: the outcome, then its report handed to the slot before returning
    let runner: Runner = Arc::new(move |req: Request, _cancel| {
        seen.lock().unwrap().push(req.strong);
        let out = rx.lock().unwrap().recv().unwrap_or(Outcome::NoFit { reason: "closed".into() });
        if let Some(slot) = &req.report {
            let heard = heard.clone();
            slot.offer(Box::new(move |said| heard.lock().unwrap().push(said)));
        }
        out
    });
    h.state_mut().ai_redraw.runner = Some(runner);
    h.state_mut().ai_redraw.route_override = Some(RouteKind::Account);
    settle(&mut h);
    let modal = egui::LayerId::new(egui::Order::Foreground, UiId::new(crate::airedraw::MODAL_ID));
    let stage = |h: &Harness<'_, crate::App>| match &h.state().ai_redraw.flow {
        None => "none",
        Some(Flow::Confirm) => "confirm",
        Some(Flow::Running(_)) => "running",
        Some(Flow::Fit { .. }) => "fit",
        Some(Flow::NoFit { .. }) => "nofit",
        Some(Flow::Failed { .. }) => "failed",
        Some(_) => "other",
    };
    let press = |h: &mut Harness<'_, crate::App>, label: &str| {
        let area = h.ctx.memory(|m| m.area_rect(modal.id)).expect("the modal is open");
        let at = h.query_all_by_role_and_label(Role::Button, label).map(|n| n.rect()).filter(|r| area.contains_rect(*r)).last()
            .unwrap_or_else(|| panic!("no {label} button in the modal")).center();
        click_at(h, at);
    };
    let wait = |h: &mut Harness<'_, crate::App>, want: &str| {
        for _ in 0..300 {
            h.step();
            if stage(h) == want { settle(h); return; }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("never reached {want}, at {}", stage(h));
    };
    let heard_now = |n: usize| {
        for _ in 0..500 {
            if reports.lock().unwrap().len() >= n { return reports.lock().unwrap().clone(); }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("only {:?} reported", reports.lock().unwrap());
    };
    let start = |h: &mut Harness<'_, crate::App>| {
        let at = h.get_by_role_and_label(Role::Button, "Make editable with AI · 2 credits").rect().center();
        click_at(h, at);
        press(h, "Continue · 2 credits");
        assert_eq!(stage(h), "running");
    };
    let (spec, png) = crate::figure_agent::render_png("scatterplot", &serde_json::json!({})).unwrap();

    // a fit the editor shows: "fit"
    start(&mut h);
    tx.send(Outcome::Fit { spec: spec.clone(), png: png.clone(), note: String::new() }).unwrap();
    wait(&mut h, "fit");
    assert_eq!(heard_now(1), ["fit"]);
    press(&mut h, "Discard");
    press(&mut h, "Close");

    // Cancel while it runs: whatever it then makes is "failed"
    start(&mut h);
    press(&mut h, "Cancel");
    assert_eq!(stage(&h), "none");
    tx.send(Outcome::Fit { spec: spec.clone(), png: png.clone(), note: String::new() }).unwrap();
    assert_eq!(heard_now(2), ["fit", "failed"], "a cancelled fit is not charged");

    // the stronger model fails; Try again runs the stronger model again
    start(&mut h);
    tx.send(Outcome::NoFit { reason: "No figure in the catalog fits this picture.".into() }).unwrap();
    wait(&mut h, "nofit");
    assert_eq!(heard_now(3)[2], "no_fit");
    press(&mut h, &crate::airedraw::strong_label(5));
    tx.send(Outcome::Failed { reason: "The AI answered 502".into() }).unwrap();
    wait(&mut h, "failed");
    press(&mut h, "Try again");
    assert_eq!(stage(&h), "running");
    assert!(h.state().ai_redraw.strong, "still the stronger model");
    tx.send(Outcome::NoFit { reason: "No figure in the catalog fits this picture.".into() }).unwrap();
    wait(&mut h, "nofit");
    let runs = asked.lock().unwrap().clone();
    assert_eq!(runs[runs.len() - 2..], [true, true], "the retry was the strong service");
    press(&mut h, "Close");
    let before = heard_now(5).len();
    assert_eq!(reports.lock().unwrap()[3..], ["failed", "no_fit"], "a failure to finish is not charged");

    // the question changes under a running redraw (a new picture): the run is stopped and its fit is "failed"
    start(&mut h);
    let crop = h.state().qedit.as_ref().unwrap().image.clone();
    h.state_mut().qedit.as_mut().unwrap().image = Some(crate::model::ImageRef { file: "media/another.png".into(), width: 10, height: 10, worksheet_alt: None });
    h.step();
    tx.send(Outcome::Fit { spec, png, note: String::new() }).unwrap();
    for _ in 0..300 {
        h.step();
        if stage(&h) == "none" { break; }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(stage(&h), "none", "the result for the old picture is dropped");
    assert_eq!(heard_now(before + 1)[before], "failed", "and not charged");
    h.state_mut().qedit.as_mut().unwrap().image = crop;
}

/// Review finding 3: the time limit stops a run, and its report is "failed" even when the run finishes later with a fit.
#[test]
fn a_redraw_past_its_time_limit_is_reported_failed() {
    use crate::airedraw::{Job, Outcome, Request, Route, Runner};
    use std::sync::{Arc, Mutex};
    let reports: Arc<Mutex<Vec<&'static str>>> = Arc::default();
    let heard = reports.clone();
    let runner: Runner = Arc::new(move |req: Request, _cancel| {
        std::thread::sleep(std::time::Duration::from_millis(60));
        let heard = heard.clone();
        req.report.as_ref().unwrap().offer(Box::new(move |said| heard.lock().unwrap().push(said)));
        let (spec, png) = crate::figure_agent::render_png("scatterplot", &serde_json::json!({})).unwrap();
        Outcome::Fit { spec, png, note: String::new() }
    });
    let req = Request { crop: vec![], stem: String::new(), label: None, route: Route::Account(crate::ai::AiCfg::default()), strong: false, question: None, report: None };
    let job = Job::start(req, runner, None, String::new(), &egui::Context::default());
    assert!(matches!(job.poll(std::time::Duration::ZERO), Some(Outcome::Failed { .. })), "past the limit");
    drop(job);
    for _ in 0..500 {
        if !reports.lock().unwrap().is_empty() { break; }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(*reports.lock().unwrap(), ["failed"]);
}

/// Review 2, finding 9: a run that panics after its session opened still reports "failed" (the report is handed to
/// the editor's slot as soon as the session opens, so a crash cannot leave the charge standing).
#[test]
fn a_redraw_that_crashes_is_reported_failed() {
    use crate::airedraw::{Job, Outcome, Request, Route, Runner, outcome_report};
    use std::sync::{Arc, Mutex};
    let reports: Arc<Mutex<Vec<&'static str>>> = Arc::default();
    let heard = reports.clone();
    let runner: Runner = Arc::new(move |req: Request, _cancel| {
        let heard = heard.clone();
        req.report.as_ref().unwrap().offer(Box::new(move |said| heard.lock().unwrap().push(said)));
        panic!("the figure engine fell over");
    });
    let req = Request { crop: vec![], stem: String::new(), label: None, route: Route::Account(crate::ai::AiCfg::default()), strong: false, question: None, report: None };
    let job = Job::start(req, runner, None, String::new(), &egui::Context::default());
    let out = loop {
        if let Some(o) = job.poll(std::time::Duration::from_secs(30)) { break o; }
        std::thread::sleep(std::time::Duration::from_millis(2));
    };
    assert!(matches!(out, Outcome::Failed { .. }));
    job.settle(outcome_report(&out, true));
    for _ in 0..500 {
        if !reports.lock().unwrap().is_empty() { break; }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(*reports.lock().unwrap(), ["failed"]);
}

