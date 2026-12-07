//! The issues panel in egui, in seSHion's report style (`components/ReportIssueButton.tsx`,
//! `app/issues/page.tsx`, `app/teacher/issues/page.tsx`, `components/IssueVoteControl.tsx`): the
//! report dialog, the Reports page and the admin triage. State and requests are in `issues`.
use super::issues::{self, IssuesModel, Report, ShotState, Sort, Stage};
use crate::{kit, theme};
use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Ui, Vec2};
use egui_phosphor::regular as ph;

/// What the dialog asked of the app this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DialogOut {
    pub close: bool,
    pub open_account: bool,
    pub open_reports: bool,
    /// "Take screenshot": hide the dialog for a frame and capture the window.
    pub take_shot: bool,
    /// "Attach screenshot" (desktop): pick an image file.
    pub attach: bool,
    /// "Send report" or "Send mine anyway": the app attaches the context.
    pub send: bool,
}

pub fn kind_color(kind: &str) -> Color32 {
    match kind {
        "bug" => theme::red(),
        // the palette's warning amber (picky, not broken), as seSHion colours a quirk
        "quirk" => kit::warn_col(),
        "enhancement" => theme::green(),
        _ => theme::accent_col(),
    }
}

pub fn status_color(status: &str) -> Color32 {
    match status {
        "open" => theme::red(),
        "in-progress" => theme::accent_col(),
        "fixed" => theme::green(),
        _ => theme::muted_col(),
    }
}

/// An outlined chip in the report's colour (seSHion's kind and status badges).
fn outline_chip(ui: &mut Ui, label: &str, color: Color32) {
    egui::Frame::new()
        .stroke(Stroke::new(1.0, color))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(label).family(theme::bold_family()).size(11.0).color(color));
        });
}

/// A picture from bytes, kept as a texture under `key` (decoded once).
fn texture(ctx: &egui::Context, key: &str, bytes: &[u8]) -> Option<egui::TextureHandle> {
    let id = egui::Id::new(("issue_tex", key));
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(t);
    }
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let t = ctx.load_texture(format!("issue_{key}"), egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], &img), egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    Some(t)
}

fn now_ms() -> i64 {
    web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// "3 days ago" (seSHion's `relativeTime`).
pub fn relative_time(ms: i64, now: i64) -> String {
    let mut value = ((now - ms) as f64 / 1000.0).max(0.0);
    for (span, unit) in [(60.0, "second"), (60.0, "minute"), (24.0, "hour"), (7.0, "day"), (4.345, "week"), (12.0, "month"), (f64::INFINITY, "year")] {
        if value < span {
            let n = value.round().max(1.0) as i64;
            return format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" });
        }
        value /= span;
    }
    "a while ago".into()
}

// ---- the report dialog ---------------------------------------------------------------------------

/// The "Report an issue" dialog (a modal over any screen). `signed_in`: the issues panel has an
/// account to send from; signed out, the dialog says so and offers the Account screen.
pub fn report_dialog(ctx: &egui::Context, m: &mut IssuesModel) -> DialogOut {
    let mut out = DialogOut::default();
    let modal = egui::Modal::new(egui::Id::new("issue_report_dialog")).frame(kit::card().inner_margin(Margin::same(20))).show(ctx, |ui| {
        ui.set_width(440.0_f32.min(ctx.content_rect().width() - 64.0).max(260.0));
        if !m.signed_in() {
            signed_out(ui, &mut out);
            return;
        }
        match m.draft.stage.clone() {
            Stage::Done => {
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("Reported — thank you!").family(theme::bold_family()).size(15.0).color(theme::green()));
                    ui.add_space(8.0);
                    if ui.link("See what everyone else has reported").clicked() {
                        out.open_reports = true;
                    }
                    ui.add_space(10.0);
                    if kit::ghost_button(ui, "Close").clicked() {
                        out.close = true;
                    }
                });
            }
            Stage::Voted => {
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("Your vote was added. Thank you!").family(theme::bold_family()).size(15.0).color(theme::green()));
                    ui.add_space(10.0);
                    if kit::ghost_button(ui, "Close").clicked() {
                        out.close = true;
                    }
                });
            }
            Stage::Known(k) => known_panel(ui, m, &k, &mut out),
            _ => form(ui, m, &mut out),
        }
    });
    // over an open editor or another modal
    ctx.move_to_top(modal.response.layer_id);
    if modal.should_close() && !matches!(m.draft.stage, Stage::Checking | Stage::Sending) {
        out.close = true;
    }
    out
}

fn signed_out(ui: &mut Ui, out: &mut DialogOut) {
    ui.label(theme::serif("Report an issue").size(20.0));
    ui.add_space(6.0);
    ui.add(egui::Label::new(theme::text("Reports are sent from your verSHion account, so sign in first. Signed in, you can also follow your report, see the reply, and vote for what others reported.")).wrap());
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        if kit::primary_button(ui, "Open account…").clicked() {
            out.open_account = true;
        }
        if kit::ghost_button(ui, "Cancel").clicked() {
            out.close = true;
        }
    });
}

fn form(ui: &mut Ui, m: &mut IssuesModel, out: &mut DialogOut) {
    let busy = matches!(m.draft.stage, Stage::Checking | Stage::Sending);
    ui.label(theme::serif("Report an issue").size(20.0));
    let badge = m.badge();
    if badge > 0 {
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::muted(if badge == 1 { "One of your reports has news.".to_string() } else { format!("{badge} of your reports have news.") }).size(12.5));
            if ui.link("See your reports").clicked() {
                out.open_reports = true;
            }
        });
    }
    ui.add_space(10.0);
    // Kind, title, description, send: the whole form on purpose (seSHion). The hint under each label
    // says what "quirk" and "improve" mean.
    ui.horizontal(|ui| {
        let w = ((ui.available_width() - 16.0) / 3.0).max(80.0);
        for (i, (value, label, hint)) in issues::KINDS.iter().enumerate() {
            let on = m.draft.kind == i;
            let color = if on { kind_color(value) } else { theme::text_col() };
            let text = RichText::new(format!("{label}\n")).family(theme::bold_family()).size(13.0).color(color);
            let mut job = egui::text::LayoutJob::default();
            text.append_to(&mut job, ui.style(), egui::FontSelection::Default, egui::Align::Center);
            RichText::new(*hint).size(11.0).color(if on { color } else { theme::muted_col() }).append_to(&mut job, ui.style(), egui::FontSelection::Default, egui::Align::Center);
            let r = ui.add_sized(
                Vec2::new(w, 44.0),
                egui::Button::new(job).fill(theme::card()).stroke(Stroke::new(if on { 1.5 } else { 1.0 }, if on { kind_color(value) } else { theme::edge() })).corner_radius(CornerRadius::same(8)),
            );
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, format!("{label}: {hint}")));
            if r.clicked() {
                m.draft.kind = i;
            }
        }
    });
    let (title_hint, body_hint) = issues::placeholder(m.draft.kind_value());
    ui.add_space(10.0);
    let title_label = ui.label(theme::strong("Title").size(13.0));
    ui.add(egui::TextEdit::singleline(&mut m.draft.title).char_limit(issues::MAX_TITLE).desired_width(f32::INFINITY).hint_text(title_hint)).labelled_by(title_label.id);
    ui.add_space(8.0);
    let body_label = ui.label(theme::strong("Description").size(13.0));
    ui.add(egui::TextEdit::multiline(&mut m.draft.message).char_limit(issues::MAX_MESSAGE).desired_rows(4).desired_width(f32::INFINITY).hint_text(body_hint)).labelled_by(body_label.id);
    ui.add_space(8.0);
    // the screenshot: taken from here, or a picture file
    ui.horizontal_wrapped(|ui| {
        if let Some(shot) = m.draft.shot.clone() {
            let key = {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                shot.bytes.hash(&mut h);
                format!("draft_{:x}", h.finish())
            };
            if let Some(t) = texture(ui.ctx(), &key, &shot.bytes) {
                ui.add(egui::Image::new(&t).max_size(Vec2::new(72.0, 48.0)).maintain_aspect_ratio(true));
            }
            ui.label(theme::muted("Screenshot attached").size(12.5));
            if ui.small_button("Remove").clicked() {
                m.draft.shot = None;
            }
        } else {
            if ui.add_enabled(!busy, egui::Button::new(format!("{}  Take screenshot", ph::CAMERA)).small()).clicked() {
                out.take_shot = true;
            }
            #[cfg(not(target_arch = "wasm32"))]
            if ui.add_enabled(!busy, egui::Button::new(format!("{}  Attach screenshot", ph::PAPERCLIP)).small()).clicked() {
                out.attach = true;
            }
            ui.label(theme::muted("optional, max 4 MB").size(11.5));
        }
    });
    if let Some(e) = &m.draft.error {
        ui.add_space(6.0);
        ui.add(egui::Label::new(RichText::new(e.as_str()).size(12.5).color(theme::bad())).wrap());
    }
    ui.add_space(6.0);
    ui.checkbox(&mut m.draft.notify, theme::text("Email me when its status changes").size(12.5));
    ui.label(theme::muted("Your screen, bank, question and app version are attached automatically.").size(11.0));
    ui.add_space(10.0);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let label = match m.draft.stage {
            Stage::Checking => "Checking...",
            Stage::Sending => "Sending...",
            _ => "Send report",
        };
        let ready = m.draft.ready() && !busy;
        if ui.add_enabled_ui(ready, |ui| kit::primary_button(ui, label)).inner.clicked() && ready {
            out.send = true;
        }
        if kit::ghost_button(ui, "Cancel").clicked() {
            out.close = true;
        }
    });
}

fn known_panel(ui: &mut Ui, m: &mut IssuesModel, k: &issues::Known, out: &mut DialogOut) {
    let (heading, line) = issues::known_text(&k.outcome);
    // their own report: no vote (you cannot second yourself), and no need to send it twice
    let own_open = k.mine && k.outcome != "fixed";
    let can_vote = !k.mine && k.outcome != "fixed";
    ui.label(theme::serif(if own_open { "You already reported this" } else { heading }).size(20.0));
    ui.add_space(6.0);
    ui.add(egui::Label::new(theme::text(line)).wrap());
    ui.add_space(8.0);
    kit::card().inner_margin(Margin::same(12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(theme::strong(format!("#{} {}", k.id, k.title)).size(13.5));
        if let Some(d) = &k.detail {
            ui.add_space(4.0);
            ui.add(egui::Label::new(theme::text(format!("Reply: {d}")).size(12.5)).wrap());
        }
        if ui.link("See it on the Reports page").clicked() {
            out.open_reports = true;
        }
    });
    if let Some(e) = &m.draft.error {
        ui.add(egui::Label::new(RichText::new(e.as_str()).size(12.5).color(theme::bad())).wrap());
    }
    ui.add_space(12.0);
    let busy = matches!(m.draft.stage, Stage::Sending);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if can_vote {
            if kit::primary_button(ui, "Add my vote").clicked() && !busy {
                m.vote_for_known();
            }
        } else if kit::primary_button(ui, "OK").clicked() {
            out.close = true;
        }
        let send = if busy { "Sending..." } else if k.outcome == "fixed" { "Still broken? Send" } else { "Send mine anyway" };
        if kit::ghost_button(ui, send).clicked() && !busy {
            m.send_anyway();
        }
        if kit::ghost_button(ui, "Back").clicked() {
            m.back_to_form();
        }
    });
}

/// A captured frame as a screenshot under the server's limit: PNG, else PNG at half size, else a quarter.
pub fn shot_from_image(image: &egui::ColorImage) -> Option<issues::Shot> {
    let (w, h) = (image.width() as u32, image.height() as u32);
    let bytes: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
    let full = image::RgbaImage::from_raw(w, h, bytes)?;
    for scale in [1u32, 2, 4] {
        let img = if scale == 1 { full.clone() } else { image::imageops::resize(&full, (w / scale).max(1), (h / scale).max(1), image::imageops::FilterType::Triangle) };
        let mut png = Vec::new();
        if img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).is_ok() && png.len() <= issues::MAX_SHOT_BYTES {
            return Some(issues::Shot { width: img.width(), height: img.height(), bytes: png });
        }
    }
    None
}

/// A picture file as a screenshot: an image the server takes, at most 4 MB.
pub fn shot_from_file(bytes: Vec<u8>) -> Result<issues::Shot, String> {
    if bytes.len() > issues::MAX_SHOT_BYTES {
        return Err("That image is over 4 MB. Try a smaller screenshot.".into());
    }
    let fmt = image::guess_format(&bytes).map_err(|_| "Screenshots must be images (PNG, JPEG, GIF, or WebP).".to_string())?;
    if !matches!(fmt, image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::Gif | image::ImageFormat::WebP) {
        return Err("Screenshots must be images (PNG, JPEG, GIF, or WebP).".into());
    }
    let (width, height) = image::load_from_memory(&bytes).map(|i| (i.width(), i.height())).map_err(|_| "That image could not be read.".to_string())?;
    Ok(issues::Shot { bytes, width, height })
}

// ---- the vote control --------------------------------------------------------------------------

/// Thumbs up, the score, thumbs down (seSHion's `IssueVoteControl`). The pressed thumb again clears the vote.
fn vote_control(ui: &mut Ui, m: &mut IssuesModel, r: &Report) {
    ui.spacing_mut().item_spacing.x = 4.0;
    let thumb = |ui: &mut Ui, icon: &str, active: bool, color: Color32, name: &str| {
        let fg = if active { theme::card() } else { theme::text_col() };
        let resp = ui.add(
            egui::Button::new(RichText::new(icon).size(13.0).color(fg))
                .fill(if active { color } else { Color32::TRANSPARENT })
                .stroke(Stroke::new(1.0, if active { color } else { theme::edge() }))
                .corner_radius(CornerRadius::same(4))
                .min_size(Vec2::splat(26.0)),
        );
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, active, name));
        resp.clicked()
    };
    if thumb(ui, ph::THUMBS_UP, r.my_vote == 1, theme::green(), &format!("Upvote report {}", r.id)) {
        m.press_thumb(r.id, 1);
    }
    let score = ui.add(egui::Label::new(RichText::new(r.score().to_string()).family(theme::bold_family()).size(13.0)).selectable(false));
    score.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, format!("score {}", r.score())));
    if thumb(ui, ph::THUMBS_DOWN, r.my_vote == -1, theme::red(), &format!("Downvote report {}", r.id)) {
        m.press_thumb(r.id, -1);
    }
}

// ---- the Reports page --------------------------------------------------------------------------

/// What the page asked of the app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PageOut {
    pub open_account: bool,
}

/// Which of the Reports page's two views is showing (admins have both).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Everyone,
    Triage,
}

/// The Reports page (Account, Reports): everyone's reports, and the triage for admins.
pub fn reports_page(ui: &mut Ui, m: &mut IssuesModel) -> PageOut {
    let mut out = PageOut::default();
    let view_id = egui::Id::new("issues_view");
    let mut view: View = ui.ctx().data(|d| d.get_temp(view_id)).unwrap_or_default();
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(theme::serif("Issue reports").size(22.0));
            ui.label(theme::muted("Vote on reports that affect you.").size(13.0));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if m.signed_in() && kit::ghost_button(ui, if m.loading { "Refreshing..." } else { "Refresh" }).clicked() {
                m.refresh();
            }
        });
    });
    ui.add_space(10.0);
    if !m.signed_in() {
        ui.label(theme::text("Sign in to see what everyone else has reported."));
        ui.add_space(8.0);
        if kit::primary_button(ui, "Open account…").clicked() {
            out.open_account = true;
        }
        return out;
    }
    if m.is_admin() {
        ui.horizontal(|ui| {
            if kit::chip_toggle(ui, "Everyone's reports", view == View::Everyone).clicked() {
                view = View::Everyone;
            }
            if kit::chip_toggle(ui, "Triage", view == View::Triage).clicked() {
                view = View::Triage;
            }
        });
        ui.add_space(10.0);
        ui.ctx().data_mut(|d| d.insert_temp(view_id, view));
    }
    // the triage is an admin's (the list says so once it is in; the choice is kept until then)
    let view = if m.is_admin() { view } else { View::Everyone };
    if let Some(e) = m.load_error.clone() {
        ui.label(RichText::new(e).size(13.0).color(theme::bad()));
    }
    if let Some(e) = m.action_error.clone() {
        ui.label(RichText::new(e).size(13.0).color(theme::bad()));
    }
    if m.list.is_none() {
        if m.loading {
            ui.label(theme::muted("Loading reports…"));
        }
        return out;
    }
    match view {
        View::Everyone => everyone(ui, m),
        View::Triage => triage(ui, m),
    }
    out
}

fn everyone(ui: &mut Ui, m: &mut IssuesModel) {
    ui.add(
        egui::Label::new(theme::muted(
            "Problems and ideas teachers reported, the most wanted first. Give a thumbs up to the ones that bother you too, so they get fixed sooner. To report one, press Report in the dock, on any page.",
        ).size(12.5))
        .wrap(),
    );
    let mine = m.mine_count();
    if mine > 0 {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if kit::chip_toggle(ui, "Everyone’s", !m.only_mine).clicked() {
                m.only_mine = false;
            }
            if kit::chip_toggle(ui, &format!("Yours ({mine})"), m.only_mine).clicked() {
                m.only_mine = true;
            }
        });
    }
    ui.add_space(10.0);
    let rows: Vec<Report> = m.ranked().into_iter().cloned().collect();
    if rows.is_empty() {
        ui.label(theme::muted("No reports yet. File one with Report in the dock.").size(13.0));
        return;
    }
    let now = now_ms();
    for r in rows {
        report_card(ui, m, &r, now);
        ui.add_space(10.0);
    }
}

fn report_card(ui: &mut Ui, m: &mut IssuesModel, r: &Report, now: i64) {
    let frame = kit::card().inner_margin(Margin::same(14)).multiply_with_opacity(if r.withdrawn { 0.6 } else { 1.0 });
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            outline_chip(ui, &issues::kind_label(&r.kind).to_uppercase(), kind_color(&r.kind));
            ui.label(theme::strong(r.title.as_str()).size(14.0));
            if r.mine {
                ui.label(RichText::new("Yours").italics().size(11.0).color(theme::muted_col()));
            }
            if r.mine && r.changed {
                kit::marker_pill(ui, "Updated");
            }
            outline_chip(ui, issues::status_label(&r.status), status_color(&r.status));
            vote_control(ui, m, r);
            if r.mine && kit::ghost_button(ui, if r.withdrawn { "Restore" } else { "Withdraw" }).clicked() {
                m.set_withdrawn(r.id, !r.withdrawn);
            }
        });
        if r.mine && r.withdrawn {
            ui.label(theme::muted("Withdrawn — only you can see this report now.").size(12.0));
        }
        ui.add_space(6.0);
        // someone else's figure request: its kind, title, status and votes only, whatever the server sent
        let private = r.kind == "figure_request" && !r.mine;
        ui.horizontal_top(|ui| {
            if r.has_screenshot && !private {
                screenshot(ui, m, r.id, Vec2::new(160.0, 110.0));
                ui.add_space(8.0);
            }
            ui.vertical(|ui| {
                if let Some(msg) = r.message.as_deref().filter(|t| !t.is_empty() && !private) {
                    ui.add(egui::Label::new(theme::text(msg).size(13.0)).wrap());
                }
                if private {
                    ui.label(theme::muted("A figure request: its picture and question stay with the teacher who sent it.").size(12.0));
                }
                if r.mine
                    && let Some(stem) = &r.stem
                {
                    ui.add(egui::Label::new(theme::muted(format!("Question: {stem}")).size(12.0)).wrap());
                }
                if let Some(note) = r.resolution_note.as_ref().filter(|_| !private) {
                    ui.add_space(4.0);
                    egui::Frame::new().fill(theme::field()).stroke(Stroke::new(1.0, theme::border())).corner_radius(CornerRadius::same(4)).inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(egui::Label::new(theme::text(format!("Reply: {note}")).size(13.0)).wrap());
                    });
                }
                ui.add_space(4.0);
                let mut meta = vec![];
                if let Some(s) = r.screen() {
                    meta.push(s.to_string());
                }
                meta.push(relative_time(r.created_at, now));
                ui.label(theme::muted(meta.join(" · ")).size(12.0));
            });
        });
    });
}

fn screenshot(ui: &mut Ui, m: &mut IssuesModel, id: i64, max: Vec2) {
    m.want_shot(id);
    match m.shots.get(&id).cloned() {
        Some(ShotState::Ready(bytes)) => {
            if let Some(t) = texture(ui.ctx(), &format!("report_{id}"), &bytes) {
                let resp = ui.add(egui::Image::new(&t).max_size(max).maintain_aspect_ratio(true).corner_radius(4));
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Image, true, format!("Screenshot attached to report #{id}")));
            }
        }
        Some(ShotState::Failed(e)) => {
            ui.label(theme::muted(e).size(11.0));
        }
        _ => {
            ui.add(egui::Spinner::new());
        }
    }
}

// ---- triage (admins) ---------------------------------------------------------------------------

fn triage(ui: &mut Ui, m: &mut IssuesModel) {
    // status chips with counts: open first, a second press shows every status
    ui.horizontal_wrapped(|ui| {
        for s in issues::STATUSES {
            let on = m.triage.status == Some(s);
            let label = format!("{} {}", issues::status_label(s), m.count(s));
            if kit::chip_toggle(ui, &label, on).clicked() {
                m.triage.status = if on { None } else { Some(s) };
            }
        }
    });
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        ui.add(egui::TextEdit::singleline(&mut m.triage.query).hint_text("Search text, reporter, question, #id").desired_width(240.0));
        let kind_label = m.triage.kind.map(issues::kind_label).unwrap_or("Any kind");
        let kind = egui::ComboBox::from_id_salt("issues_kind_filter").selected_text(kind_label).show_ui(ui, |ui| {
            ui.selectable_value(&mut m.triage.kind, None, "Any kind");
            for k in ["bug", "quirk", "enhancement", "figure_request"] {
                ui.selectable_value(&mut m.triage.kind, Some(k), issues::kind_label(k));
            }
        });
        kind.response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, "Filter by kind"));
        let sort = egui::ComboBox::from_id_salt("issues_sort").selected_text(m.triage.sort.label()).show_ui(ui, |ui| {
            for s in Sort::ALL {
                ui.selectable_value(&mut m.triage.sort, s, s.label());
            }
        });
        sort.response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, "Sort reports"));
        if ui.button(format!("{}  Copy for agent", ph::COPY)).on_hover_text("A work order for a coding agent: every report shown, with its context.").clicked() {
            let text = agent_prompt(&m.triaged().into_iter().cloned().collect::<Vec<_>>());
            ui.ctx().copy_text(text);
        }
    });
    ui.add_space(10.0);
    let rows: Vec<Report> = m.triaged().into_iter().cloned().collect();
    if rows.is_empty() {
        let any = m.list.as_ref().is_some_and(|l| !l.reports.is_empty());
        let filters = m.triage.status != Some("open") || m.triage.kind.is_some() || !m.triage.query.trim().is_empty();
        ui.label(theme::muted(if !any { "No reports yet. Teachers file these with Report in the dock." } else if filters { "No reports match these filters." } else { "Nothing open. Nice." }).size(13.0));
        return;
    }
    for r in rows {
        triage_card(ui, m, &r);
        ui.add_space(10.0);
    }
}

fn triage_card(ui: &mut Ui, m: &mut IssuesModel, r: &Report) {
    let figure = r.kind == "figure_request";
    kit::card().inner_margin(Margin::same(14)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let open = m.triage.open.contains(&r.id);
        ui.horizontal_wrapped(|ui| {
            let caret = if open { ph::CARET_DOWN } else { ph::CARET_RIGHT };
            let t = ui.add(egui::Button::new(caret).frame(false));
            t.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{} report {}", if open { "Collapse" } else { "Expand" }, r.id)));
            if t.clicked() {
                if open {
                    m.triage.open.remove(&r.id);
                } else {
                    m.triage.open.insert(r.id);
                }
            }
            outline_chip(ui, &issues::kind_label(&r.kind).to_uppercase(), kind_color(&r.kind));
            ui.label(theme::strong(format!("#{} {}", r.id, r.title)).size(14.0));
            ui.label(theme::muted(format!("{} · {}", r.reporter_email.as_deref().unwrap_or("?"), relative_time(r.created_at, now_ms()))).size(12.0));
            if r.withdrawn {
                ui.label(RichText::new("Withdrawn").italics().size(11.0).color(theme::muted_col()));
            }
        });
        ui.horizontal_wrapped(|ui| {
            vote_control(ui, m, r);
            ui.add_space(8.0);
            let mut status = issues::STATUSES.iter().copied().find(|s| *s == r.status).unwrap_or("open");
            let before = status;
            let combo = egui::ComboBox::from_id_salt(("issue_status", r.id)).selected_text(RichText::new(issues::status_label(status)).color(status_color(status))).show_ui(ui, |ui| {
                for s in issues::STATUSES {
                    ui.selectable_value(&mut status, s, issues::status_label(s));
                }
            });
            combo.response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, format!("Status for report {}", r.id)));
            if status != before {
                m.set_status(r.id, status);
            }
            if let Some(n) = &r.resolution_note {
                ui.label(theme::muted(format!("Reply: {}", n.chars().take(80).collect::<String>())).size(12.0));
            }
        });
        if !open {
            return;
        }
        ui.add_space(8.0);
        ui.horizontal_top(|ui| {
            if r.has_screenshot {
                screenshot(ui, m, r.id, Vec2::new(320.0, 240.0));
                ui.add_space(10.0);
            }
            ui.vertical(|ui| {
                if let Some(msg) = r.message.as_deref().filter(|t| !t.is_empty()) {
                    ui.add(egui::Label::new(theme::text(msg).size(13.0)).wrap());
                }
                if let Some(stem) = &r.stem {
                    ui.add(egui::Label::new(theme::text(format!("Question: {stem}")).size(12.5)).wrap());
                }
                for (k, label) in [("screen", "Screen"), ("bank", "Bank"), ("question", "Question"), ("computer", "Computer")] {
                    if let Some(v) = r.context.get(k).and_then(serde_json::Value::as_str) {
                        ui.label(theme::muted(format!("{label}: {v}")).size(12.0));
                    }
                }
                if let Some(v) = &r.app_version {
                    ui.label(theme::muted(format!("App: {v}")).size(12.0));
                }
                if let Some(rep) = r.context.get("possibleRepeatOf").and_then(|p| p.get("id")).and_then(serde_json::Value::as_i64) {
                    ui.label(theme::muted(format!("Sent anyway past a match: #{rep}")).size(12.0));
                }
                if r.has_screenshot && !figure {
                    let mut shared = r.screenshot_shared;
                    if ui.checkbox(&mut shared, theme::text("Show the screenshot to everyone").size(12.5)).changed() {
                        m.set_shared(r.id, shared);
                    }
                }
            });
        });
        ui.add_space(8.0);
        let label = ui.label(theme::strong(if figure { "Reply (shown to the reporter only)" } else { "Reply (shown to the reporter, and to anyone else viewing this report)" }).size(12.5));
        let mut note = m.note_text(r.id);
        let edit = ui.add(
            egui::TextEdit::multiline(&mut note)
                .char_limit(issues::MAX_NOTE)
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                .hint_text("e.g. Fixed by keeping page breaks in the import. Or: Deferred — this needs a new figure type first."),
        );
        let edit = edit.labelled_by(label.id);
        if edit.changed() {
            m.triage.notes.insert(r.id, note.clone());
        }
        ui.horizontal(|ui| {
            let unchanged = note.trim() == r.resolution_note.as_deref().unwrap_or("").trim();
            if ui.add_enabled_ui(!unchanged, |ui| kit::ghost_button(ui, "Save reply")).inner.clicked() && !unchanged {
                m.save_reply(r.id);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if m.triage.confirm_delete == Some(r.id) {
                    if kit::danger_text_button(ui, "Delete for good").clicked() {
                        m.delete(r.id);
                    }
                    if ui.button("Keep it").clicked() {
                        m.triage.confirm_delete = None;
                    }
                    ui.label(theme::muted(format!("Delete report #{} permanently? Its screenshot goes too. To close a real report, set it to Fixed.", r.id)).size(12.0));
                } else if kit::danger_text_button(ui, "Delete").clicked() {
                    m.triage.confirm_delete = Some(r.id);
                }
            });
        });
    });
}

/// A paste-ready work order for a coding agent (seSHion's `buildAgentPrompt`), with the scope line that
/// keeps a one-line report from becoming a licence to reorganise a file.
pub fn agent_prompt(reports: &[Report]) -> String {
    let mut out = vec![
        "These are issue reports filed by teachers in the verSHion app.".to_string(),
        String::new(),
        "For each one: reproduce it if you can, fix the root cause, and state which".into(),
        "report number your change addresses. If a report is not actionable, say so".into(),
        "and why rather than guessing. Do not change anything the report does not".into(),
        "touch.".into(),
        String::new(),
    ];
    for r in reports {
        out.push(format!("## #{} [{}] {}", r.id, r.kind, r.title));
        out.push(String::new());
        out.push(r.message.clone().unwrap_or_default());
        out.push(String::new());
        for (k, label) in [("screen", "screen"), ("bank", "bank"), ("question", "question"), ("computer", "computer")] {
            if let Some(v) = r.context.get(k).and_then(serde_json::Value::as_str) {
                out.push(format!("- {label}: {v}"));
            }
        }
        if let Some(v) = &r.app_version {
            out.push(format!("- app: {v}"));
        }
        if let Some(s) = &r.stem {
            out.push(format!("- question text: {s}"));
        }
        if r.has_screenshot {
            out.push(format!("- screenshot: /issues/{}/screenshot", r.id));
        }
        out.extend(["".into(), "---".into(), "".into()]);
    }
    out.join("\n")
}

/// A count badge on a control's top right corner (the report button's news).
pub fn paint_badge(ui: &Ui, rect: egui::Rect, n: usize) {
    if n == 0 {
        return;
    }
    let text = if n > 9 { "9+".to_string() } else { n.to_string() };
    let galley = ui.painter().layout_no_wrap(text, egui::FontId::new(10.0, theme::bold_family()), theme::on_accent_col());
    let w = (galley.size().x + 8.0).max(16.0);
    let center = egui::pos2(rect.right() - 2.0, rect.top() + 2.0);
    let r = egui::Rect::from_center_size(center, Vec2::new(w, 16.0));
    ui.painter().rect_filled(r, CornerRadius::same(8), theme::accent_col());
    ui.painter().galley(r.center() - galley.size() / 2.0, galley, theme::on_accent_col());
}

/// Asks the app for the Reports page's triage (the Shared page's admin tab offers it beside its own screens).
pub fn request_triage(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::new("issues_view"), View::Triage);
        d.insert_temp(egui::Id::new("issues_triage_asked"), true);
    });
}

/// The triage was asked for this frame (taken once).
pub fn take_triage_request(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::new("issues_triage_asked"))).unwrap_or(false)
}

/// The Reports page's link text on the Account page: "Reports", with the news count when there is some.
pub fn reports_link_label(m: &IssuesModel) -> String {
    match m.badge() {
        0 => format!("{}  Reports", ph::LIST_BULLETS),
        n => format!("{}  Reports · {n} new", ph::LIST_BULLETS),
    }
}
