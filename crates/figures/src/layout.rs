//! The one print-layout rule the figures need: how large a picture of a given pixel size prints.
//! (The app's `layout` re-exports these, so the page layout and the figures agree by construction.)

/// Printed size (pt) of a question's picture: 0.75 pt per pixel at most, no wider than `avail_w`, no taller than
/// [`PICTURE_MAX_H_PT`].
pub fn picture_size_pt(w_px: u32, h_px: u32, avail_w: f64) -> (f64, f64) {
    let (w, h) = (w_px.max(1) as f64, h_px.max(1) as f64);
    let s = 0.75_f64.min(avail_w.max(36.0) / w).min(PICTURE_MAX_H_PT / h);
    (w * s, h * s)
}

/// Tallest a question's picture prints (3 inches).
pub const PICTURE_MAX_H_PT: f64 = 216.0;
