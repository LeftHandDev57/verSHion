//! The transformed time plots used to compare integrated rate laws.
use super::{ax_title, axis, path_d, samples, text_el, text_w, Frame, Setup, FONT};
use crate::figures::svg::Doc;

#[derive(Clone, Copy)]
pub(super) enum Transform {
    Log,
    Reciprocal,
}

impl Transform {
    fn value(self, concentration: f64) -> f64 {
        match self {
            Self::Log => concentration.ln(),
            Self::Reciprocal => concentration.recip(),
        }
    }

    fn title(self) -> (&'static str, &'static str) {
        match self {
            Self::Log => ("ln [A]", ""),
            Self::Reciprocal => ("1/[A]", "1/M"),
        }
    }
}

pub(super) fn draw_transform(
    doc: &mut Doc,
    setup: &Setup,
    panel: Frame,
    lab: f64,
    print: bool,
    transform: Transform,
) {
    let kin = setup.kin;
    let xa = &setup.xa;
    // A zero-order reaction reaches zero in finite time. Choose a readable scale before
    // depletion, then draw to the edge of that scale using the actual concentration.
    let depletion = kin.t_end();
    let scale_end = depletion.map_or(xa.hi, |_| xa.hi.min(kin.t_frac(4)));
    let start = transform.value(kin.a0);
    let end = transform.value(kin.conc(scale_end));
    let ya = match transform {
        Transform::Log => {
            let pad = 0.06 * (start - end);
            axis(end - pad, start + pad, 5.0)
        }
        Transform::Reciprocal => axis(0.0, end * 1.04, 5.0),
    };
    let fs = 12.0 * lab;
    let title_size = 14.0 * lab;
    let tick_width = ya.ticks.iter().map(|(_, text)| text_w(text, fs)).fold(0.0, f64::max);
    let frame = Frame {
        l: (18.0 + 1.12 * title_size + tick_width).round(),
        y0: ya.lo,
        y1: ya.hi,
        ..panel
    };
    let (left, right, top, bottom) = (frame.left(), frame.right(), frame.top(), frame.bottom());
    let ink = "#111111";
    let tick = "#444444";
    if setup.grid {
        let grid = if print { "#d9d9d9" } else { "#e4e7ec" };
        for (v, _) in xa.ticks.iter().skip(1) {
            let x = frame.px(*v);
            doc.line(x, top, x, bottom, grid, 1.0);
        }
        for (v, _) in ya.ticks.iter().skip(1) {
            let y = frame.py(*v);
            doc.line(left, y, right, y, grid, 1.0);
        }
    }

    let curve_end = if depletion.is_some() {
        let min_concentration = match transform {
            Transform::Log => ya.lo.exp(),
            Transform::Reciprocal => ya.hi.recip(),
        };
        xa.hi.min((kin.a0 - min_concentration) / kin.k)
    } else {
        xa.hi
    };
    let points: Vec<_> = samples(0.0, curve_end, 320, &[])
        .into_iter()
        .map(|t| (frame.px(t), frame.py(transform.value(kin.conc(t)))))
        .collect();
    let color = if print { "#000000" } else { "#1f5fbf" };
    doc.path(&path_d(&points), "none", color, 2.6);

    doc.line(left, top, left, bottom, ink, 1.6);
    doc.line(left, bottom, right, bottom, ink, 1.6);
    for (v, label) in &xa.ticks {
        let x = frame.px(*v);
        doc.line(x, bottom, x, bottom + 5.0, ink, 1.2);
        doc.raw(&text_el(x, bottom + 7.0 + 0.76 * fs, fs, "middle", tick, label, "axis"));
    }
    for (v, label) in &ya.ticks {
        let y = frame.py(*v);
        doc.line(left - 5.0, y, left, y, ink, 1.2);
        doc.raw(&text_el(left - 8.0, y + 0.36 * fs, fs, "end", tick, label, "axis"));
    }
    let time_title = ax_title("Time", "s", xa.exp);
    let time_y = bottom + 16.0 + 1.2 * fs + 0.76 * title_size;
    doc.raw(&text_el((left + right) / 2.0, time_y, title_size, "middle", ink, &time_title, "axis"));
    let (name, unit) = transform.title();
    let y_title = ax_title(name, unit, ya.exp);
    let tx = 4.0 + 0.84 * title_size;
    let ty = (top + bottom) / 2.0;
    doc.raw(&format!(
        r#"<text x="{tx:.2}" y="{ty:.2}" font-size="{title_size:.2}" text-anchor="middle" font-family="{FONT}" fill="{ink}" transform="rotate(-90 {tx:.2} {ty:.2})" data-o="axis">{y_title}</text>"#,
    ));
}
