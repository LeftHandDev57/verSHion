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
            let tmp = std::env::temp_dir().join(format!("vs-make-editable-{}", std::process::id()));
            crate::store::init(Box::new(crate::store::FsBackend::new(tmp)));
            crate::store::put_image(&png()).expect("stored crop")
        })
        .clone();
    let mut app = crate::App::new_from(&egui::Context::default());
    app.store = Default::default();
    let mut q = crate::formats::make_question("Label the triangle.".into(), crate::model::Kind::Short { sample: String::new() });
    q.image = Some(img);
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
    let mut h = Harness::builder().with_size(egui::vec2(1280.0, 900.0)).with_step_dt(0.01).build_ui_state(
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
