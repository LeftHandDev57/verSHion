//! The transformed time plots used to compare integrated rate laws.
use super::{ax_title, axis, path_d, samples, text_el, text_w, Axis, Frame, Order, Placement, Pt, Quantity, Setup};
use crate::figures::svg::Doc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transform {
    Log,
    Reciprocal,
}

impl Transform {
    pub(super) fn quantity(self) -> Quantity {
        match self {
            Self::Log => Quantity::Log,
            Self::Reciprocal => Quantity::Reciprocal,
        }
    }

    pub(super) fn value(self, concentration: f64) -> f64 {
        match self {
            Self::Log => concentration.ln(),
            Self::Reciprocal => concentration.recip(),
        }
    }

    pub(super) fn concentration(self, value: f64) -> f64 {
        match self {
            Self::Log => value.exp(),
            Self::Reciprocal if value > 0.0 => value.recip(),
            Self::Reciprocal => f64::NAN,
        }
    }

    pub(super) fn title(self) -> (&'static str, &'static str) {
        match self {
            Self::Log => ("ln [A]", ""),
            Self::Reciprocal => ("1/[A]", "1/M"),
        }
    }

    pub(super) fn is_linear(self, order: Order) -> bool {
        matches!((self, order), (Self::Log, Order::First) | (Self::Reciprocal, Order::Second))
    }

    pub(super) fn axis(self, setup: &Setup, data: &[Pt]) -> Axis {
        let kin = setup.kin;
        // For zero order, set a readable scale before the transform diverges at depletion.
        let scale_end = if kin.t_end().is_some() {
            setup.x1.min(kin.t_frac(4))
        } else {
            setup.x1
        };
        let start = self.value(kin.a0);
        let end = self.value(kin.conc(scale_end));
        let range = match self {
            Self::Log => {
                let pad = 0.06 * (start - end);
                axis(end - pad, start + pad, 5.0)
            }
            Self::Reciprocal => axis(0.0, end * 1.04, 5.0),
        };
        if setup.scatter > 0.0 { fit_data(range, data, Some(self), 5.0) } else { range }
    }

    fn curve_end(self, setup: &Setup, axis: &Axis) -> f64 {
        let kin = setup.kin;
        if kin.t_end().is_none() {
            return setup.x1;
        }
        let min_concentration = match self {
            Self::Log => axis.lo.exp(),
            Self::Reciprocal => axis.hi.recip(),
        };
        setup.x1.min((kin.a0 - min_concentration) / kin.k)
    }

    pub(super) fn points(self, setup: &Setup, frame: Frame, axis: &Axis) -> Vec<Pt> {
        samples(0.0, self.curve_end(setup, axis), 320, &[])
            .into_iter()
            .map(|t| (frame.px(t), frame.py(self.value(setup.kin.conc(t)))))
            .collect()
    }
}

pub(super) fn draw_transform(
    doc: &mut Doc,
    setup: &Setup,
    panel: Frame,
    lab: f64,
    print: bool,
    transform: Transform,
    data: &[Pt],
) {
    let xa = &setup.xa;
    let ya = transform.axis(setup, data);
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

    if setup.series.curve() {
        let points = transform.points(setup, frame, &ya);
        let color = if print { "#000000" } else { "#1f5fbf" };
        doc.path(&path_d(&points), "none", color, 2.6);
    }

    doc.line(left, top, left, bottom, ink, 1.6);
    doc.line(left, bottom, right, bottom, ink, 1.6);
    for (v, label) in xa.ticks.iter().filter(|_| setup.axis_numbers) {
        let x = frame.px(*v);
        doc.line(x, bottom, x, bottom + 5.0, ink, 1.2);
        doc.raw(&text_el(x, bottom + 7.0 + 0.76 * fs, fs, "middle", tick, label, "axis"));
    }
    for (v, label) in ya.ticks.iter().filter(|_| setup.axis_numbers) {
        let y = frame.py(*v);
        doc.line(left - 5.0, y, left, y, ink, 1.2);
        doc.raw(&text_el(left - 8.0, y + 0.36 * fs, fs, "end", tick, label, "axis"));
    }
    let time_title = setup.label(&ax_title("Time", "s", setup.axis_exponent(xa.exp)));
    let time_y = bottom + 16.0 + 1.2 * fs + 0.76 * title_size;
    setup.axis_title(Quantity::Time).draw(doc, &time_title, Placement {
        at: ((left + right) / 2.0, time_y),
        font: title_size, room: right - left, vertical: false, fit_automatic: false,
        exponent: setup.axis_exponent(xa.exp),
    });
    let (name, unit) = transform.title();
    let y_title = setup.label(&ax_title(name, unit, setup.axis_exponent(ya.exp)));
    setup.axis_title(transform.quantity()).draw(doc, &y_title, Placement {
        at: (4.0 + 0.84 * title_size, (top + bottom) / 2.0),
        font: title_size, room: bottom - top, vertical: true, fit_automatic: !setup.uses_default_labels(),
        exponent: setup.axis_exponent(ya.exp),
    });
    draw_data_points(doc, frame, data, Some(transform), print);
}

pub(super) fn fit_data(range: Axis, data: &[Pt], transform: Option<Transform>, tick_target: f64) -> Axis {
    let (lo, hi) = data.iter().fold((range.lo, range.hi), |(lo, hi), &(_, concentration)| {
        let y = transform.map_or(concentration, |transform| transform.value(concentration));
        (lo.min(y), hi.max(y))
    });
    if lo < range.lo || hi > range.hi { axis(lo, hi, tick_target) } else { range }
}

pub(super) fn draw_data_points(doc: &mut Doc, frame: Frame, data: &[Pt], transform: Option<Transform>, print: bool) {
    let ink = if print { "#000000" } else { "#132441" };
    for &(time, concentration) in data {
        let value = transform.map_or(concentration, |transform| transform.value(concentration));
        let (x, y) = (frame.px(time), frame.py(value));
        // Diamonds distinguish sampled measurements from the circular guide markers in Print too.
        let radius = 4.5;
        let (left, right, top, bottom) = (x - radius, x + radius, y - radius, y + radius);
        doc.raw(&format!(
            r##"<polygon points="{x:.3},{top:.3} {right:.3},{y:.3} {x:.3},{bottom:.3} {left:.3},{y:.3}" fill="{ink}" stroke="#ffffff" stroke-width="1" data-o="mark" data-f="sample"/>"##,
        ));
    }
}
