use super::{esc, fit_label_font, fit_user_title_font, sup, text_el, text_w, Doc, ParamDef, Params, Pt, FONT, MODES};

#[derive(Clone, Copy)]
pub(super) enum Quantity {
    Time,
    Concentration,
    Log,
    Reciprocal,
    Rate,
}

const QUANTITIES: [Quantity; 5] = [
    Quantity::Time, Quantity::Concentration, Quantity::Log, Quantity::Reciprocal, Quantity::Rate,
];

impl Quantity {
    fn controls(self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            Self::Time => ("time_title_style", "time_title_text", "Time axis title", "Time title text"),
            Self::Concentration => ("concentration_title_style", "concentration_title_text", "Concentration axis title", "Concentration title text"),
            Self::Log => ("log_title_style", "log_title_text", "Log axis title", "Log title text"),
            Self::Reciprocal => ("reciprocal_title_style", "reciprocal_title_text", "Reciprocal axis title", "Reciprocal title text"),
            Self::Rate => ("rate_title_style", "rate_title_text", "Rate axis title", "Rate title text"),
        }
    }
}

pub(super) fn params() -> impl Iterator<Item = ParamDef> {
    QUANTITIES.into_iter().flat_map(|quantity| {
        let (style, text, label, text_label) = quantity.controls();
        [
            ParamDef::choice(style, label, &super::super::frame::TITLE3, "Text"),
            ParamDef::text(text, text_label, "").hint("An empty field uses the title from the reactant and units"),
        ]
    })
}

pub(super) fn relevant(key: &str, p: &Params) -> bool {
    for quantity in QUANTITIES {
        let (style, text, _, _) = quantity.controls();
        let available = !matches!(quantity, Quantity::Rate) || p.s("mode") == MODES[2];
        if key == style { return available; }
        if key == text { return available && !matches!(p.s(style), "None" | "Blank line"); }
    }
    true
}

#[derive(Clone, Debug)]
pub(super) enum AxisTitle {
    Automatic,
    Text(String),
    Blank,
    Hidden,
}

pub(super) fn read(p: &Params) -> [AxisTitle; QUANTITIES.len()] {
    QUANTITIES.map(|quantity| {
        let (style, text, _, _) = quantity.controls();
        match p.s(style) {
            "None" => AxisTitle::Hidden,
            "Blank line" => AxisTitle::Blank,
            _ => {
                let text = p.s(text).trim();
                if text.is_empty() { AxisTitle::Automatic } else { AxisTitle::Text(text.to_owned()) }
            }
        }
    })
}

pub(super) struct Placement {
    pub at: Pt,
    pub font: f64,
    pub room: f64,
    pub vertical: bool,
    pub fit_automatic: bool,
    pub exponent: i32,
}

const INK: &str = "#111111";

impl AxisTitle {
    pub(super) fn draw(&self, doc: &mut Doc, automatic: &str, placement: Placement) {
        let Placement { at: (mut x, mut y), font, mut room, vertical, fit_automatic, exponent } = placement;
        if exponent != 0 && !matches!(self, Self::Automatic) {
            // The numeric ticks still use mantissas, even when the teacher
            // has supplied, blanked or hidden the axis title.
            let scale = format!("× 10{}", sup(exponent));
            let scale_font = 0.82 * font;
            let width = text_w(&scale, scale_font);
            let offset = (room - width) / 2.0;
            let at = if vertical { (x, y - offset) } else { (x + offset, y) };
            caption(doc, &scale, at, scale_font, vertical, "axis-scale");
            let reserve = width + 8.0;
            room = (room - reserve).max(8.0);
            if vertical { y += reserve / 2.0; } else { x -= reserve / 2.0; }
        }
        let (label, size) = match self {
            Self::Automatic => (automatic, if fit_automatic { fit_label_font(automatic, font, room) } else { font }),
            Self::Text(label) => (label.as_str(), fit_user_title_font(label, font, room - 6.0)),
            Self::Blank => {
                let half = (room * 0.23).min(5.0 * font);
                let (dx, dy) = if vertical { (0.0, half) } else { (half, 0.0) };
                doc.raw(&format!(r##"<line x1="{:.2}" y1="{:.2}" x2="{:.2}" y2="{:.2}" stroke="{INK}" stroke-width="1.2" data-o="axis-title"/>"##, x - dx, y - dy, x + dx, y + dy));
                return;
            }
            Self::Hidden => return,
        };
        caption(doc, label, (x, y), size, vertical, "axis");
    }
}

fn caption(doc: &mut Doc, label: &str, (x, y): Pt, size: f64, vertical: bool, kind: &str) {
    if vertical {
        doc.raw(&format!(r##"<text x="{x:.2}" y="{y:.2}" font-size="{size:.2}" text-anchor="middle" font-family="{FONT}" fill="{INK}" transform="rotate(-90 {x:.2} {y:.2})" data-o="{kind}">{}</text>"##, esc(label)));
    } else {
        doc.raw(&text_el(x, y, size, "middle", INK, label, kind));
    }
}
