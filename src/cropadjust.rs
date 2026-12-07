//! "Adjust crop": a modal over the question editor that shows an imported figure's whole source
//! page with the current crop as a rectangle. The teacher drags its edges, corners or middle; the
//! rest of the page stays visible, dimmed. "Use this crop" re-cuts the picture from the stored page
//! at its full resolution. The geometry (view to page, the drag step, clamping) is plain functions.
use egui::{Align, Color32, CornerRadius, CursorIcon, Id as UiId, Layout, Modal, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::model::ImageRef;
use crate::theme;

/// egui memory key the editor's image row sets to open the modal.
pub const REQ_KEY: &str = "vershion_crop_adjust_request";
/// Id of the modal's area (its layer is `Order::Foreground` with this id).
pub const MODAL_ID: &str = "vershion_crop_adjust";
/// How near (points) the pointer must be to an edge or corner to take it.
const GRAB_TOL: f32 = 10.0;
/// Side of a drawn handle square.
const HANDLE: f32 = 8.0;

/// Asks for the modal; it opens over the editor on the next draw (see `App::draw_crop_adjust`).
pub fn request(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(UiId::new(REQ_KEY), true));
}

fn take_request(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| d.remove_temp::<bool>(UiId::new(REQ_KEY))).unwrap_or(false)
}

/// Which edges a drag moves. All four: the whole rectangle moves, keeping its size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Grab {
    pub left: bool,
    pub top: bool,
    pub right: bool,
    pub bottom: bool,
}

impl Grab {
    pub const MOVE: Grab = Grab { left: true, top: true, right: true, bottom: true };

    fn is_move(self) -> bool {
        self == Grab::MOVE
    }

    fn cursor(self) -> CursorIcon {
        match (self.left, self.top, self.right, self.bottom) {
            (true, true, true, true) => CursorIcon::Grab,
            (true, true, false, false) | (false, false, true, true) => CursorIcon::ResizeNwSe,
            (false, true, true, false) | (true, false, false, true) => CursorIcon::ResizeNeSw,
            (true, false, false, false) | (false, false, true, false) => CursorIcon::ResizeHorizontal,
            _ => CursorIcon::ResizeVertical,
        }
    }
}

/// The modal's state while it is open.
pub struct CropAdjust {
    /// The source page as stored.
    pub page: ImageRef,
    /// The crop in page pixels: left, top, right, bottom.
    pub rect: [f32; 4],
    /// Where the page was drawn last frame (for tests and hit testing).
    pub view: Rect,
    /// The drag under way: what it moves, the rectangle and the pointer (page pixels) at its start.
    drag: Option<(Grab, [f32; 4], Pos2)>,
}

impl CropAdjust {
    pub fn new(src: &crate::store::CropSource) -> CropAdjust {
        let r = src.rect;
        CropAdjust { page: src.page.clone(), rect: [r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32], view: Rect::NOTHING, drag: None }
    }

    fn page_size(&self) -> Vec2 {
        Vec2::new(self.page.width as f32, self.page.height as f32)
    }
}

/// The scale that fits a `page`-sized picture into `avail` (never above 2x).
pub fn fit_scale(page: Vec2, avail: Vec2) -> f32 {
    if page.x <= 0.0 || page.y <= 0.0 {
        return 1.0;
    }
    (avail.x / page.x).min(avail.y / page.y).clamp(0.01, 2.0)
}

/// A point of the view (the page drawn into `view`) in page pixels, clamped to the page.
pub fn to_page(view: Rect, page: Vec2, p: Pos2) -> Pos2 {
    let s = view.width() / page.x.max(1.0);
    Pos2::new(((p.x - view.left()) / s).clamp(0.0, page.x), ((p.y - view.top()) / s).clamp(0.0, page.y))
}

/// The crop rectangle (page pixels) on screen.
pub fn to_view(view: Rect, page: Vec2, rect: [f32; 4]) -> Rect {
    let s = view.width() / page.x.max(1.0);
    Rect::from_min_max(view.min + Vec2::new(rect[0], rect[1]) * s, view.min + Vec2::new(rect[2], rect[3]) * s)
}

/// What a press at `p` takes: the nearest edge or corner within `tol` of the on-screen crop
/// `crop`, the whole rectangle from inside it, or nothing.
pub fn grab_at(crop: Rect, p: Pos2, tol: f32) -> Option<Grab> {
    let within_y = p.y >= crop.top() - tol && p.y <= crop.bottom() + tol;
    let within_x = p.x >= crop.left() - tol && p.x <= crop.right() + tol;
    let g = Grab {
        left: within_y && (p.x - crop.left()).abs() <= tol,
        right: within_y && (p.x - crop.right()).abs() <= tol,
        top: within_x && (p.y - crop.top()).abs() <= tol,
        bottom: within_x && (p.y - crop.bottom()).abs() <= tol,
    };
    // a small crop can be near both opposite edges: keep the nearer one
    let g = Grab {
        left: g.left && (!g.right || (p.x - crop.left()).abs() <= (p.x - crop.right()).abs()),
        right: g.right && (!g.left || (p.x - crop.right()).abs() < (p.x - crop.left()).abs()),
        top: g.top && (!g.bottom || (p.y - crop.top()).abs() <= (p.y - crop.bottom()).abs()),
        bottom: g.bottom && (!g.top || (p.y - crop.bottom()).abs() < (p.y - crop.top()).abs()),
    };
    if g != Grab::default() {
        Some(g)
    } else if crop.contains(p) {
        Some(Grab::MOVE)
    } else {
        None
    }
}

/// `start` with the grabbed edges moved by `delta` (page pixels), kept on the page and at least
/// `min` pixels wide and tall; a move keeps the size and stays on the page.
pub fn drag_rect(start: [f32; 4], g: Grab, delta: Vec2, page: Vec2, min: f32) -> [f32; 4] {
    let [mut l, mut t, mut r, mut b] = start;
    if g.is_move() {
        let (w, h) = (r - l, b - t);
        l = (l + delta.x).clamp(0.0, (page.x - w).max(0.0));
        t = (t + delta.y).clamp(0.0, (page.y - h).max(0.0));
        return [l, t, l + w, t + h];
    }
    let min_w = min.min(page.x);
    let min_h = min.min(page.y);
    if g.left {
        l = (l + delta.x).clamp(0.0, r - min_w);
    }
    if g.right {
        r = (r + delta.x).clamp(l + min_w, page.x);
    }
    if g.top {
        t = (t + delta.y).clamp(0.0, b - min_h);
    }
    if g.bottom {
        b = (b + delta.y).clamp(t + min_h, page.y);
    }
    [l, t, r, b]
}

/// The rectangle in whole page pixels, clamped to a `w` x `h` page and at least `min` (or the
/// page) wide and tall.
pub fn page_px(rect: [f32; 4], w: u32, h: u32, min: u32) -> [u32; 4] {
    let clamp = |v: f32, max: u32| (v.round().max(0.0) as u32).min(max);
    let (min_w, min_h) = (min.min(w), min.min(h));
    let mut l = clamp(rect[0], w);
    let mut t = clamp(rect[1], h);
    let mut r = clamp(rect[2], w).max(l);
    let mut b = clamp(rect[3], h).max(t);
    if r - l < min_w {
        r = (l + min_w).min(w);
        l = r - min_w;
    }
    if b - t < min_h {
        b = (t + min_h).min(h);
        t = b - min_h;
    }
    [l, t, r, b]
}

/// Cuts `rect` (page pixels) from the stored page and stores the crop.
pub fn recut(page: &ImageRef, rect: [u32; 4]) -> Result<ImageRef, String> {
    let bytes = crate::store::read_media(&page.file).ok_or("the source page is missing from the store")?;
    let img = image::load_from_memory(&bytes).map_err(|e| format!("the source page could not be read ({e})"))?;
    let [l, t, r, b] = page_px([rect[0] as f32, rect[1] as f32, rect[2] as f32, rect[3] as f32], img.width(), img.height(), crate::ditto::MIN_CROP_PX);
    let piece = img.crop_imm(l, t, r - l, b - t);
    let mut png = Vec::new();
    piece.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).map_err(|e| e.to_string())?;
    crate::store::put_image(&png)
}

/// The page with the crop: dimmed outside, outlined, with eight handles; drags move it.
fn crop_view(ui: &mut Ui, tex: &egui::TextureHandle, st: &mut CropAdjust, avail: Vec2) {
    let page = st.page_size();
    let scale = fit_scale(page, avail);
    let (view, resp) = ui.allocate_exact_size(page * scale, Sense::click_and_drag());
    st.view = view;
    let p = ui.painter_at(view.expand(HANDLE));
    p.image(tex.id(), view, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    let crop = to_view(view, page, st.rect);
    let dim = Color32::from_black_alpha(110);
    for r in [
        Rect::from_min_max(view.min, Pos2::new(view.right(), crop.top())),
        Rect::from_min_max(Pos2::new(view.left(), crop.bottom()), view.max),
        Rect::from_min_max(Pos2::new(view.left(), crop.top()), Pos2::new(crop.left(), crop.bottom())),
        Rect::from_min_max(Pos2::new(crop.right(), crop.top()), Pos2::new(view.right(), crop.bottom())),
    ] {
        if r.is_positive() {
            p.rect_filled(r, CornerRadius::ZERO, dim);
        }
    }
    p.rect_stroke(view, CornerRadius::ZERO, Stroke::new(1.0, theme::border()), StrokeKind::Outside);
    p.rect_stroke(crop, CornerRadius::ZERO, Stroke::new(2.0, theme::accent_col()), StrokeKind::Middle);
    for (x, y) in [(0.0, 0.0), (0.5, 0.0), (1.0, 0.0), (0.0, 0.5), (1.0, 0.5), (0.0, 1.0), (0.5, 1.0), (1.0, 1.0)] {
        let c = Pos2::new(crop.left() + crop.width() * x, crop.top() + crop.height() * y);
        let h = Rect::from_center_size(c, Vec2::splat(HANDLE));
        p.rect_filled(h, CornerRadius::same(2), theme::card());
        p.rect_stroke(h, CornerRadius::same(2), Stroke::new(1.5, theme::accent_col()), StrokeKind::Middle);
    }

    if resp.drag_started() {
        let origin = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos());
        st.drag = origin.and_then(|o| grab_at(crop, o, GRAB_TOL).map(|g| (g, st.rect, to_page(view, page, o))));
    }
    if let Some((g, start, from)) = st.drag {
        ui.ctx().set_cursor_icon(if g.is_move() { CursorIcon::Grabbing } else { g.cursor() });
        if let Some(now) = resp.interact_pointer_pos() {
            let delta = to_page(view, page, now) - from;
            st.rect = drag_rect(start, g, delta, page, crate::ditto::MIN_CROP_PX as f32);
        }
        if resp.drag_stopped() || !resp.dragged() {
            st.drag = None;
        }
    } else if let Some(h) = resp.hover_pos().and_then(|h| grab_at(crop, h, GRAB_TOL)) {
        ui.ctx().set_cursor_icon(h.cursor());
    }
}

/// What the modal's footer asked for.
enum Step {
    None,
    Use,
    Cancel,
}

impl crate::App {
    /// The Adjust crop modal of the question editor. Call after the editor (and its figure picker)
    /// so it stacks on top; consumes the request the editor's image row sets.
    pub fn draw_crop_adjust(&mut self, ctx: &egui::Context) {
        if self.qedit.is_none() {
            self.crop_adjust = None;
            take_request(ctx);
            return;
        }
        if take_request(ctx) {
            self.crop_adjust = self.qedit.as_ref().filter(|d| d.can_adjust_crop()).and_then(|d| d.crop_source.as_ref()).map(CropAdjust::new);
        }
        let Some(mut st) = self.crop_adjust.take() else { return };
        let Some(tex) = crate::qedit::media_texture(&mut self.textures, ctx, &st.page.file) else {
            self.toast_err("Couldn't open the page this figure was cropped from.");
            return;
        };
        let screen = theme::area_or(ctx.viewport_rect());
        let m = Modal::new(UiId::new(MODAL_ID)).show(ctx, |ui| {
            let w = (screen.width() - 80.0).clamp(300.0, 980.0);
            ui.set_width(w);
            ui.label(theme::serif_strong("Adjust crop").size(21.0));
            ui.label(theme::muted("Drag the edges or corners to take in what the crop missed; drag inside to move it.").size(12.0));
            ui.add_space(8.0);
            let avail = Vec2::new(w, (screen.height() - 220.0).max(160.0));
            ui.vertical_centered(|ui| crop_view(ui, &tex, &mut st, avail));
            ui.add_space(6.0);
            let [l, t, r, b] = page_px(st.rect, st.page.width, st.page.height, crate::ditto::MIN_CROP_PX);
            let mut step = Step::None;
            ui.horizontal(|ui| {
                ui.label(theme::muted(format!("{} × {} px", r - l, b - t)).size(11.5));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if crate::kit::primary_button(ui, "Use this crop").clicked() {
                        step = Step::Use;
                    }
                    if crate::kit::ghost_button(ui, "Cancel").clicked() {
                        step = Step::Cancel;
                    }
                });
            });
            step
        });
        // Over the editor: a modal of the same order raised when it first shows (see the picker).
        ctx.move_to_top(m.response.layer_id);
        match m.inner {
            Step::Use => {
                let rect = page_px(st.rect, st.page.width, st.page.height, crate::ditto::MIN_CROP_PX);
                match recut(&st.page, rect) {
                    Ok(img) => {
                        if let Some(d) = self.qedit.as_mut() {
                            d.apply_adjusted_crop(img, rect);
                        }
                    }
                    Err(e) => {
                        self.toast_err(format!("Couldn't cut the new crop: {e}"));
                        self.crop_adjust = Some(st);
                    }
                }
            }
            Step::Cancel => {}
            Step::None => {
                if !m.should_close() {
                    self.crop_adjust = Some(st);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_points_map_to_page_pixels_and_clamp_to_the_page() {
        let page = Vec2::new(1000.0, 2000.0);
        let s = fit_scale(page, Vec2::new(800.0, 500.0));
        assert_eq!(s, 0.25, "fits the height");
        let view = Rect::from_min_size(Pos2::new(100.0, 50.0), page * s);
        assert_eq!(to_page(view, page, Pos2::new(150.0, 100.0)), Pos2::new(200.0, 200.0));
        assert_eq!(to_page(view, page, Pos2::new(0.0, 900.0)), Pos2::new(0.0, 2000.0), "clamped to the page");
        let r = to_view(view, page, [200.0, 200.0, 600.0, 1000.0]);
        assert_eq!(r, Rect::from_min_max(Pos2::new(150.0, 100.0), Pos2::new(250.0, 300.0)));
    }

    #[test]
    fn edges_corners_and_the_middle_are_grabbed() {
        let crop = Rect::from_min_max(Pos2::new(100.0, 100.0), Pos2::new(300.0, 200.0));
        assert_eq!(grab_at(crop, Pos2::new(303.0, 150.0), 10.0), Some(Grab { right: true, ..Default::default() }));
        assert_eq!(grab_at(crop, Pos2::new(98.0, 98.0), 10.0), Some(Grab { left: true, top: true, ..Default::default() }));
        assert_eq!(grab_at(crop, Pos2::new(200.0, 205.0), 10.0), Some(Grab { bottom: true, ..Default::default() }));
        assert_eq!(grab_at(crop, Pos2::new(200.0, 150.0), 10.0), Some(Grab::MOVE));
        assert_eq!(grab_at(crop, Pos2::new(400.0, 150.0), 10.0), None);
        // a crop narrower than twice the reach: the nearer edge only
        let thin = Rect::from_min_max(Pos2::new(100.0, 100.0), Pos2::new(112.0, 200.0));
        assert_eq!(grab_at(thin, Pos2::new(110.0, 150.0), 10.0), Some(Grab { right: true, ..Default::default() }));
    }

    #[test]
    fn a_drag_moves_the_grabbed_edges_keeps_the_least_size_and_stays_on_the_page() {
        let page = Vec2::new(1000.0, 800.0);
        let start = [100.0, 100.0, 300.0, 200.0];
        let right = Grab { right: true, ..Default::default() };
        assert_eq!(drag_rect(start, right, Vec2::new(50.0, 30.0), page, 24.0), [100.0, 100.0, 350.0, 200.0]);
        assert_eq!(drag_rect(start, right, Vec2::new(5000.0, 0.0), page, 24.0), [100.0, 100.0, 1000.0, 200.0], "to the page edge");
        assert_eq!(drag_rect(start, right, Vec2::new(-500.0, 0.0), page, 24.0), [100.0, 100.0, 124.0, 200.0], "never under the least width");
        let corner = Grab { left: true, top: true, ..Default::default() };
        assert_eq!(drag_rect(start, corner, Vec2::new(-150.0, -40.0), page, 24.0), [0.0, 60.0, 300.0, 200.0]);
        assert_eq!(drag_rect(start, Grab::MOVE, Vec2::new(900.0, -500.0), page, 24.0), [800.0, 0.0, 1000.0, 100.0], "a move keeps the size on the page");
    }

    #[test]
    fn page_pixels_round_clamp_and_keep_the_least_size() {
        assert_eq!(page_px([10.4, 20.6, 110.5, 90.2], 200, 100, 24), [10, 21, 111, 90]);
        assert_eq!(page_px([-5.0, -5.0, 500.0, 500.0], 200, 100, 24), [0, 0, 200, 100]);
        assert_eq!(page_px([190.0, 90.0, 195.0, 92.0], 200, 100, 24), [176, 76, 200, 100], "grown to 24 inside the page");
    }
}
