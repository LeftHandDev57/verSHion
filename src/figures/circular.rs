//! Circular motion in top, vertical, and conical pendulum views.
use super::circle::num;
use super::svg::{self, Doc};
use super::*;

pub const ID: &str = "circular-motion";
const RADIAL_ACCELERATION: &str = r#"a<tspan font-size="75%" baseline-shift="sub">c</tspan>"#;
const RADIAL_FORCE: &str = r#"F<tspan font-size="75%" baseline-shift="sub">c</tspan>"#;
const WEIGHT_LABEL: &str = r#"F<tspan font-size="75%" baseline-shift="sub">g</tspan>"#;
const NORMAL_LABEL: &str = r#"F<tspan font-size="75%" baseline-shift="sub">N</tspan>"#;
const INK: &str = "#111111";
const PATH: &str = "#8a8f99";
const PATH_PRINT: &str = "#777777";
const VEL: &str = "#1f5fbf";
const ACC: &str = "#c0392b";
const VEL_PRINT: &str = "#333333";
const ACC_PRINT: &str = "#555555";
const LABEL_TEXT: &str = "Text";
const LABEL_BLANK: &str = "Blank line";
const LABEL_NONE: &str = "None";
const LABEL_MODES: &[&str] = &[LABEL_TEXT, LABEL_BLANK, LABEL_NONE];
const BALL: &str = "Ball";
const BLOCK: &str = "Block";
const RADIUS: &str = "Radius";
const DIAMETER: &str = "Diameter";
pub(crate) const RADIUS_CHOICES: &[&str] = &[LABEL_NONE, RADIUS];
const BLANK: &str = "_____";
const W: f64 = 470.0;
const H: f64 = 360.0;
const CX: f64 = 235.0;
const CY: f64 = 150.0;
const R: f64 = 105.0;
const ROWS_Y0: f64 = 300.0;
const ROW_H: f64 = 18.0;
const ROW_FS: f64 = 15.0;
const TOP_VIEW: &str = "Top view";
const OPEN_ORBIT: &str = "Open orbit";
const STRING: &str = "String";
const TURNTABLE: &str = "Turntable";
const ROAD: &str = "Road";
const MAX_POSITIONS: i64 = 8;
const LOOP: &str = "Loop";
const HILL: &str = "Hill";
const DIP: &str = "Dip";
const INTO_PAGE: &str = "Into the page";
const OUT_OF_PAGE: &str = "Out of the page";
const HILL_SPEED: f64 = 3.0;
const HILL_CONTACT: &str = "At the crest the body loses contact with the hill.";
const LOOP_CONTACT: &str = "At the top the body loses contact with the loop.";
const VERTICAL: &str = "Vertical circle";
const CONICAL: &str = "Conical pendulum";
const PENDULUM_ANGLE_MIN: i64 = 15;
const PENDULUM_ANGLE_MAX: i64 = 60;
const PENDULUM_ANGLE_DEFAULT: i64 = 30;
const TOP: &str = "Top";
const BOTTOM: &str = "Bottom";
const SIDE: &str = "Side";
const ALL_THREE: &str = "All three";
const BOTH: &str = "Top and bottom";
const CCW: &str = "Counterclockwise";
const CW: &str = "Clockwise";
const G: f64 = 9.81;
const SLACK: &str = "At the top the string goes slack. The ball leaves the circular path.";

pub fn defs() -> Vec<FigureDef> {
    vec![FigureDef {
        id: ID,
        subject: Subject::Physics,
        title: "Circular motion",
        blurb: "Draw circular motion from above, in a vertical circle, or as a conical pendulum.",
        params,
        render,
    }]
}

fn params() -> Vec<ParamDef> {
    vec![
        ParamDef::choice("setup", "Setup", &[TOP_VIEW, VERTICAL, CONICAL], TOP_VIEW),
        ParamDef::choice("surroundings", "Surroundings", &[OPEN_ORBIT, STRING, TURNTABLE, ROAD], OPEN_ORBIT),
        ParamDef::bool("second_body", "Add an inner object", false)
            .hint("At half the orbital radius and the same angular speed, the second object moves half as fast."),
        ParamDef::int("positions", "Positions on the orbit", 1, MAX_POSITIONS, 1)
            .hint("With five or more positions, the vectors at the first position carry the labels."),
        ParamDef::choice("vertical_surface", "Surface", &[STRING, LOOP, HILL, DIP], STRING),
        ParamDef::choice("position", "Drawn at", &[TOP, BOTTOM, SIDE, BOTH, ALL_THREE], BOTH),
        ParamDef::choice("direction", "Going round", &[CCW, CW], CCW),
        ParamDef::choice("top_direction", "Orbit direction", &[CCW, CW], CW),
        ParamDef::float("mass", "Mass (kg)", 0.1, 20.0, 0.1, 2.0),
        ParamDef::float("radius", "Radius (m)", 0.2, 5.0, 0.1, 1.5),
        ParamDef::float("speed", "Speed (m/s)", 0.2, 30.0, 0.1, 6.0)
            .hint("In a vertical circle, use the instantaneous speed at each position shown."),
        ParamDef::float("hill_speed", "Crest speed (m/s)", 0.2, 30.0, 0.1, HILL_SPEED),
        ParamDef::float("angle", "Where the body is (degrees)", 0.0, 360.0, 5.0, 40.0),
        ParamDef::int("pendulum_angle", "String tilt from vertical (°)", PENDULUM_ANGLE_MIN, PENDULUM_ANGLE_MAX, PENDULUM_ANGLE_DEFAULT),
        ParamDef::choice("pend_angle_lab_mode", "Angle label", LABEL_MODES, LABEL_NONE),
        ParamDef::text("pend_angle_lab", "Angle label text", "θ"),
        ParamDef::choice("pend_length_lab_mode", "String length label", LABEL_MODES, LABEL_NONE),
        ParamDef::text("pend_length_lab", "String length label text", "L"),
        ParamDef::bool("show_velocity", "Velocity", true),
        ParamDef::choice("velocity_lab_mode", "Velocity label", LABEL_MODES, LABEL_TEXT),
        ParamDef::text("velocity_lab", "Velocity label text", "v"),
        ParamDef::choice("pend_velocity_direction", "Velocity direction", &[OUT_OF_PAGE, INTO_PAGE], OUT_OF_PAGE),
        ParamDef::bool("show_acceleration", "Centripetal acceleration", true),
        ParamDef::choice("acceleration_lab_mode", "Acceleration label", LABEL_MODES, LABEL_TEXT),
        ParamDef::text("acceleration_lab", "Acceleration label text", "")
            .hint("Leave the text empty for the standard acceleration symbol."),
        ParamDef::bool("show_inward_force", "Inward force", false),
        ParamDef::choice("inward_force_lab_mode", "Inward force label", LABEL_MODES, LABEL_TEXT),
        ParamDef::text("inward_force_lab", "Inward force label text", "")
            .hint("Leave the text empty for the standard inward force symbol."),
        ParamDef::bool("show_forces", "Forces on the object", true),
        ParamDef::choice("gravity_lab_mode", "Gravity label", LABEL_MODES, LABEL_TEXT),
        ParamDef::text("gravity_lab", "Gravity label text", "")
            .hint("Leave the text empty for the standard gravity symbol."),
        ParamDef::choice("tension_lab_mode", "Tension label", LABEL_MODES, LABEL_TEXT),
        ParamDef::text("tension_lab", "Tension label text", "")
            .hint("Leave the text empty for the standard tension symbol."),
        ParamDef::choice("normal_lab_mode", "Normal force label", LABEL_MODES, LABEL_TEXT),
        ParamDef::text("normal_lab", "Normal force label text", "")
            .hint("Leave the text empty for the standard normal-force symbol."),
        ParamDef::bool("tension_components", "Tension components", false),
        ParamDef::choice("tension_x_lab_mode", "Horizontal tension label", LABEL_MODES, LABEL_TEXT),
        ParamDef::text("tension_x_lab", "Horizontal tension label text", ""),
        ParamDef::choice("tension_y_lab_mode", "Vertical tension label", LABEL_MODES, LABEL_TEXT),
        ParamDef::text("tension_y_lab", "Vertical tension label text", ""),
        ParamDef::choice("radius_mark", "Radius or diameter", &[LABEL_NONE, RADIUS, DIAMETER], LABEL_NONE),
        ParamDef::choice("radius_mark_lab_mode", "Measure label", LABEL_MODES, LABEL_TEXT),
        ParamDef::text("radius_mark_lab", "Measure label text", "")
            .hint("Leave the text empty for the radius or diameter symbol."),
        ParamDef::bool("angular_mark", "Angular speed", false),
        ParamDef::choice("angular_mark_lab_mode", "Angular speed label", LABEL_MODES, LABEL_TEXT),
        ParamDef::text("angular_mark_lab", "Angular speed label text", "")
            .hint("Leave the text empty for ω."),
        ParamDef::bool("first_angle_mark", "First-position angle", false),
        ParamDef::choice("first_angle_lab_mode", "First-position angle label", LABEL_MODES, LABEL_TEXT),
        ParamDef::text("first_angle_lab", "First-position angle label text", "")
            .hint("Leave the text empty for θ."),
        ParamDef::bool("position_letters", "Letter positions", false),
        ParamDef::choice("object_shape", "Shape", &[BALL, BLOCK], BALL),
        ParamDef::choice("object_lab_mode", "Object label", LABEL_MODES, LABEL_NONE),
        ParamDef::text("object_lab", "Object label text", "m"),
        ParamDef::choice("vector_notation", "Vector notation", &[LABEL_NONE, "Arrow", "Bold"], LABEL_NONE),
        ParamDef::int("dec", "Decimal places", 1, 4, 2),
        answers_param(),
        svg::style_param(),
        svg::label_size_param(),
    ]
}

fn render(p: &Params) -> String {
    match p.s("setup") {
        VERTICAL => render_vertical(p),
        CONICAL => render_conical(p),
        _ => build(p).0,
    }
}

fn vertical(p: &Params) -> bool { p.s("setup") == VERTICAL }

pub(super) fn relevant(key: &str, p: &Params) -> bool {
    match key {
        "vertical_surface" | "direction" => vertical(p),
        "position" => vertical(p) && !matches!(p.s("vertical_surface"), HILL | DIP),
        "angle" | "surroundings" | "positions" | "top_direction" => p.s("setup") == TOP_VIEW,
        "second_body" => p.s("setup") == TOP_VIEW && p.s("surroundings") == TURNTABLE,
        "pendulum_angle" | "pend_angle_lab_mode" | "pend_length_lab_mode" => p.s("setup") == CONICAL,
        "pend_velocity_direction" => p.s("setup") == CONICAL && velocity_visible(p),
        "velocity_lab_mode" => velocity_visible(p),
        "velocity_lab" => velocity_visible(p) && p.s("velocity_lab_mode") == LABEL_TEXT,
        "show_inward_force" => p.s("setup") == TOP_VIEW,
        "inward_force_lab_mode" => p.s("setup") == TOP_VIEW && p.b("show_inward_force"),
        "inward_force_lab" => p.s("setup") == TOP_VIEW && p.b("show_inward_force") && p.s("inward_force_lab_mode") == LABEL_TEXT,
        "show_forces" => matches!(p.s("setup"), VERTICAL | CONICAL),
        "gravity_lab_mode" => matches!(p.s("setup"), VERTICAL | CONICAL) && forces_visible(p),
        "gravity_lab" => matches!(p.s("setup"), VERTICAL | CONICAL) && forces_visible(p) && p.s("gravity_lab_mode") == LABEL_TEXT,
        "tension_lab_mode" => has_tension(p) && forces_visible(p),
        "tension_lab" => has_tension(p) && forces_visible(p) && p.s("tension_lab_mode") == LABEL_TEXT,
        "normal_lab_mode" => vertical(p) && is_track_surface(p.s("vertical_surface")) && forces_visible(p),
        "normal_lab" => vertical(p) && is_track_surface(p.s("vertical_surface")) && forces_visible(p) && p.s("normal_lab_mode") == LABEL_TEXT,
        "tension_components" => p.s("setup") == CONICAL && forces_visible(p),
        "tension_x_lab_mode" | "tension_y_lab_mode" => p.s("setup") == CONICAL && forces_visible(p) && p.b("tension_components"),
        "tension_x_lab" => p.s("setup") == CONICAL && forces_visible(p) && p.b("tension_components") && p.s("tension_x_lab_mode") == LABEL_TEXT,
        "tension_y_lab" => p.s("setup") == CONICAL && forces_visible(p) && p.b("tension_components") && p.s("tension_y_lab_mode") == LABEL_TEXT,
        "radius_mark_lab_mode" => radius_mark(p) != LABEL_NONE,
        "radius_mark_lab" => radius_mark(p) != LABEL_NONE && p.s("radius_mark_lab_mode") == LABEL_TEXT,
        "angular_mark" => p.s("setup") == TOP_VIEW,
        "angular_mark_lab_mode" => p.s("setup") == TOP_VIEW && p.b("angular_mark"),
        "angular_mark_lab" => p.s("setup") == TOP_VIEW && p.b("angular_mark") && p.s("angular_mark_lab_mode") == LABEL_TEXT,
        "first_angle_mark" => p.s("setup") == TOP_VIEW,
        "first_angle_lab_mode" => p.s("setup") == TOP_VIEW && p.b("first_angle_mark"),
        "first_angle_lab" => p.s("setup") == TOP_VIEW && p.b("first_angle_mark") && p.s("first_angle_lab_mode") == LABEL_TEXT,
        "position_letters" => matches!(p.s("setup"), TOP_VIEW | VERTICAL),
        "object_lab" => p.s("object_lab_mode") == LABEL_TEXT,
        "acceleration_lab_mode" => acceleration_visible(p),
        "acceleration_lab" => acceleration_visible(p) && p.s("acceleration_lab_mode") == LABEL_TEXT,
        "pend_angle_lab" => p.s("setup") == CONICAL && p.s("pend_angle_lab_mode") == LABEL_TEXT,
        "pend_length_lab" => p.s("setup") == CONICAL && p.s("pend_length_lab_mode") == LABEL_TEXT,
        "speed" => p.s("setup") != CONICAL && !on_hill(p),
        "hill_speed" => on_hill(p),
        _ => true,
    }
}

fn on_hill(p: &Params) -> bool { vertical(p) && p.s("vertical_surface") == HILL }

pub(crate) fn radius_only(p: &Params) -> bool {
    p.s("setup") == CONICAL || (vertical(p) && matches!(p.s("vertical_surface"), HILL | DIP))
}

pub(crate) fn radius_mark(p: &Params) -> &'static str {
    match p.s("radius_mark") {
        RADIUS => RADIUS,
        DIAMETER if radius_only(p) => RADIUS,
        DIAMETER => DIAMETER,
        _ => LABEL_NONE,
    }
}

fn measure_label(p: &Params, mark: &str, font: f64, room: f64) -> Option<(String, f64)> {
    let standard = if mark == DIAMETER { "d" } else { "r" };
    let text = p.s("radius_mark_lab");
    let markup = vector_label(p.s("radius_mark_lab_mode"), text, standard)?;
    let chars = if markup == BLANK { BLANK.len() } else { text.trim().chars().count().min(15) };
    let size = font.min(room / (0.82 * chars as f64 + 1.0));
    Some((markup, size))
}

/// (mass, radius, speed).
pub fn given(p: &Params) -> (f64, f64, f64) {
    let fin = |v: f64, lo: f64, hi: f64, d: f64| if v.is_finite() { v.clamp(lo, hi) } else { d };
    let speed = if on_hill(p) {
        fin(p.0.get("hill_speed").map_or(HILL_SPEED, |_| p.f("hill_speed")), 0.2, 30.0, HILL_SPEED)
    } else {
        fin(p.f("speed"), 0.2, 30.0, 1.0)
    };
    (fin(p.f("mass"), 0.1, 20.0, 1.0), fin(p.f("radius"), 0.2, 5.0, 1.0), speed)
}

/// (centripetal acceleration, centripetal force, angular speed, period).
pub fn derived(p: &Params) -> (f64, f64, f64, f64) {
    let (m, r, v) = given(p);
    (v * v / r, m * v * v / r, v / r, 2.0 * std::f64::consts::PI * r / v)
}

/// A number that never rounds a real value to "0": when the chosen precision would, it prints more places. A speed
/// of 0.2 m/s on a 1.5 m circle is a real 0.03 m/s\u{b2}, not zero, and a teacher reading "0" would be misled.
fn q(v: f64, dec: i64) -> String {
    let s = num(v, dec);
    let all_zero = s.trim_start_matches('\u{2212}').chars().filter(|c| c.is_ascii_digit()).all(|c| c == '0');
    if v != 0.0 && all_zero { num(v, 4) } else { s }
}

struct VerticalForces {
    weight: f64,
    top_tension: Option<f64>,
    bottom_tension: f64,
    acceleration: f64,
}

fn vertical_forces(p: &Params) -> VerticalForces {
    let (m, r, v) = given(p);
    let acceleration = v * v / r;
    // At a crest the normal force points outward. Inside a loop it points inward.
    let top = if on_hill(p) { G - acceleration } else { acceleration - G };
    // Round-off at v = sqrt(gr) should give a straight string with zero tension.
    let tol = 8.0 * f64::EPSILON * G;
    let top_tension = if top < -tol { None } else if top.abs() <= tol { Some(0.0) } else { Some(m * top) };
    VerticalForces { weight: m * G, top_tension, bottom_tension: m * (acceleration + G), acceleration }
}

fn vertical_positions(p: &Params) -> (bool, bool) {
    match p.s("vertical_surface") {
        HILL => (true, false),
        DIP => (false, true),
        _ => match p.s("position") {
            TOP => (true, false),
            BOTTOM => (false, true),
            SIDE => (false, false),
            _ => (true, true),
        },
    }
}

fn draw_vertical_side(p: &Params) -> bool {
    !matches!(p.s("vertical_surface"), HILL | DIP) && matches!(p.s("position"), SIDE | ALL_THREE)
}

fn contact_message(p: &Params) -> &'static str {
    match p.s("vertical_surface") {
        HILL => HILL_CONTACT,
        LOOP => LOOP_CONTACT,
        _ if p.s("object_shape") == BLOCK => "At the top the string goes slack. The block leaves the circular path.",
        _ => SLACK,
    }
}

pub fn warnings(p: &Params) -> Vec<String> {
    if vertical(p) && vertical_positions(p).0 && vertical_forces(p).top_tension.is_none() {
        vec![contact_message(p).into()]
    } else {
        Vec::new()
    }
}

fn text_el(x: f64, y: f64, size: f64, anchor: &str, fill: &str, s: &str) -> String {
    text_markup(x, y, size, anchor, fill, &svg::esc(s))
}

fn text_markup(x: f64, y: f64, size: f64, anchor: &str, fill: &str, markup: &str) -> String {
    format!(
        r##"<text x="{x:.2}" y="{y:.2}" font-size="{size}" text-anchor="{anchor}" font-family="Noto Sans, Liberation Sans, DejaVu Sans, Arial, sans-serif" fill="{fill}" stroke="#fff" stroke-width="2.2" paint-order="stroke" stroke-linejoin="round">{markup}</text>"##
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum VectorNotation {
    Plain,
    Arrow,
    Bold,
}

impl VectorNotation {
    fn from_params(p: &Params) -> Self {
        match p.s("vector_notation") {
            "Arrow" => Self::Arrow,
            "Bold" => Self::Bold,
            _ => Self::Plain,
        }
    }

    fn label(self, x: f64, y: f64, size: f64, anchor: &str, ink: &str, markup: &str) -> String {
        if self == Self::Plain || markup == BLANK {
            return text_markup(x, y, size, anchor, ink, markup);
        }
        let (base, plain) = label_widths(markup, crate::fonts::Face::NotoRegular);
        if self == Self::Bold {
            let (_, bold) = label_widths(markup, crate::fonts::Face::NotoBold);
            let size = size * (plain / bold.max(0.01)).min(1.0);
            let markup = format!(r#"<tspan font-weight="bold">{markup}</tspan>"#);
            return text_markup(x, y, size, anchor, ink, &markup);
        }

        // Fit the notation inside about the same space as the undressed label.
        let font = size * 0.86;
        let baseline = y + size * 0.08;
        let label = text_markup(x, baseline, font, anchor, ink, markup);
        let width = plain * font;
        let start = match anchor { "start" => x, "end" => x - width, _ => x - width / 2.0 };
        // Subscripts remain to the side of the arrow, which sits above the base symbol.
        let end = start + font * base.max(0.45);
        let ay = baseline - font * 0.9;
        let head = (end - start).min(font * 0.48) * 0.55;
        let half = font * 0.12;
        let stroke = (font * 0.08).max(0.6);
        format!(r#"{label}<path d="M {start:.2} {ay:.2} H {end:.2}" fill="none" stroke="{ink}" stroke-width="{stroke:.2}"/><path d="M {end:.2} {ay:.2} L {:.2} {:.2} V {:.2} Z" fill="{ink}"/>"#,
            end - head, ay - half, ay + half)
    }
}

fn label_widths(markup: &str, face: crate::fonts::Face) -> (f64, f64) {
    let xml = format!("<label>{markup}</label>");
    let Ok(doc) = roxmltree::Document::parse(&xml) else { return (0.55, 0.55) };
    let font = ttf_parser::Face::parse(face.bytes(), 0).ok();
    let mut base = 0.0;
    let mut total = 0.0;
    for node in doc.root_element().children() {
        let width: f64 = node.text().unwrap_or_default().chars().map(|c| {
            font.as_ref().and_then(|f| f.glyph_index(c).and_then(|g| f.glyph_hor_advance(g))
                .map(|units| f64::from(units) / f64::from(f.units_per_em()))).unwrap_or(0.55)
        }).sum();
        if node.is_text() {
            base += width;
            total += width;
        } else {
            total += width * 0.75;
        }
    }
    (base, total.max(0.01))
}

fn letter_position(d: &mut Doc, (x, y): (f64, f64), index: usize, font: f64, ink: &str) {
    let letter = char::from(b'A' + index as u8);
    d.raw(&text_el(x, y + 0.34 * font, font, "middle", ink, &letter.to_string()));
}

fn draw_object(
    d: &mut Doc,
    p: &Params,
    (x, y): (f64, f64),
    radius: f64,
    angle: f64,
    (fill, ink, stroke): (&str, &str, f64),
) {
    if p.s("object_shape") == BLOCK {
        d.raw(&format!(r#"<g transform="translate({x:.2},{y:.2}) rotate({angle:.2})">"#));
        d.rect(-radius, -radius, 2.0 * radius, 2.0 * radius, "#fff", ink, stroke.max(1.5));
        d.raw("</g>");
    } else {
        d.circle(x, y, radius, fill, ink, stroke);
    }
}

fn object_label(p: &Params) -> Option<String> {
    let name = p.s("object_lab").trim();
    match p.s("object_lab_mode") {
        LABEL_BLANK => Some(BLANK.into()),
        LABEL_TEXT => Some(if name.is_empty() { "m".into() } else { name.into() }),
        _ => None,
    }
}

fn indexed_object_label(name: &str, index: usize) -> String {
    let name = svg::esc(name);
    format!(r#"{name}<tspan font-size="75%" baseline-shift="sub">{index}</tspan>"#)
}

fn object_key_lines(name: &str, role: &str, index: Option<usize>, width: f64, size: f64) -> Vec<String> {
    let caption = format!("{role}  {name}");
    let mut lines = super::stats::bar::wrap(&caption, 0.85 * (width - 48.0), size, true).unwrap_or_default();
    let last = lines.len().saturating_sub(1);
    for (i, line) in lines.iter_mut().enumerate() {
        *line = match index {
            Some(n) if i == last => indexed_object_label(line, n),
            _ => svg::esc(line),
        };
    }
    lines
}

fn draw_object_key(d: &mut Doc, lines: &[String], y: f64, step: f64, font: f64, ink: &str) {
    for (i, line) in lines.iter().enumerate() {
        d.raw(&text_markup(24.0, y + i as f64 * step, font, "start", ink, line));
    }
}

fn circulation(d: &mut Doc, center: (f64, f64), radius: f64, mid: f64, sweep: f64, direction: f64, ink: &str) {
    let end = mid - direction * sweep / 2.0;
    d.arc(center.0, center.1, radius, mid + direction * sweep / 2.0, end, ink, 1.3);
    let (sin, cos) = end.to_radians().sin_cos();
    let tip = (center.0 + radius * cos, center.1 - radius * sin);
    let length = (0.48 * radius).min(6.5);
    let base = (tip.0 - direction * sin * length, tip.1 - direction * cos * length);
    let half = 0.44 * length;
    d.poly(&[tip, (base.0 - cos * half, base.1 + sin * half), (base.0 + cos * half, base.1 - sin * half)], ink, ink, 0.5);
}

fn circulation_between_rays(positions: i64, mark: &str, datum: Option<f64>) -> (f64, f64) {
    let step = 360.0 / positions as f64;
    let mut rays: Vec<f64> = (0..=positions).map(|i| i as f64 * step).collect();
    if mark == DIAMETER {
        rays.extend([90.0, 270.0]);
    }
    rays.extend(datum);
    rays.sort_by(f64::total_cmp);
    let gap = rays.windows(2).max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0]))).unwrap();
    ((gap[0] + gap[1]) / 2.0, 0.8 * (gap[1] - gap[0]))
}

pub struct Report {
    pub accel: f64,
    pub force: f64,
    pub period: f64,
    /// Where the body is, in pixels.
    pub body: (f64, f64),
}

pub fn build(p: &Params) -> (String, Report) {
    let (m, r, v) = given(p);
    let (a, fcent, omega, period) = derived(p);
    let dec = p.i("dec").clamp(1, 4);
    let print = p.s("style") == "Print";
    let ans = p.b(SHOW_ANSWERS);
    let lab = svg::label_factor(p.s("label_size"));
    let notation = VectorNotation::from_params(p);
    let (ink, path, vel, acc) = (
        if print { "#555555" } else { INK },
        if print { PATH_PRINT } else { PATH },
        if print { VEL_PRINT } else { VEL },
        if print { ACC_PRINT } else { ACC },
    );

    let surroundings = p.s("surroundings");
    let positions = p.i("positions").clamp(1, MAX_POSITIONS);
    let lettered = p.b("position_letters");
    let letter_clearance = if lettered { 25.0 * lab } else { 0.0 };
    let body_label = object_label(p);
    let show_velocity = velocity_visible(p);
    let velocity_text = velocity_label(p);
    let wide_velocity_label = show_velocity && velocity_text.as_deref().is_some_and(|text| text != "v");
    let inline_label = body_label.as_deref().filter(|name| name.chars().count() <= 14 && !wide_velocity_label);
    let body_font = 13.0 * lab;
    let second_body = surroundings == TURNTABLE && p.b("second_body");
    let long_mark_label = p.s("radius_mark_lab_mode") == LABEL_TEXT && p.s("radius_mark_lab").trim().chars().count() > 7;
    let mark = radius_mark(p);
    let show_omega = p.b("angular_mark");
    let first_degrees = p.f("angle").clamp(0.0, 360.0);
    let first_angle = first_degrees.to_radians();
    let show_angle = p.b("first_angle_mark") && first_degrees > 0.0;
    let acceleration_blank = acceleration_visible(p) && p.s("acceleration_lab_mode") == LABEL_BLANK;
    let angle_mode = p.s("first_angle_lab_mode");
    let angle_text = p.s("first_angle_lab");
    let angle_chars = angle_text.trim().chars().count();
    let angle_label = show_angle.then(|| vector_label(angle_mode, angle_text, "θ")).flatten();
    let custom_acceleration = acceleration_visible(p) && p.s("acceleration_lab_mode") == LABEL_TEXT
        && !p.s("acceleration_lab").trim().is_empty();
    let angle_below = positions > 1 || second_body || show_omega || mark != LABEL_NONE
        || p.b("show_inward_force") || acceleration_blank || custom_acceleration
        || (angle_mode == LABEL_TEXT && angle_chars > 2);
    let angle_key_height = if angle_below && angle_label.is_some() { 22.0 * lab } else { 0.0 };
    let omega_mode = p.s("angular_mark_lab_mode");
    let omega_text = p.s("angular_mark_lab");
    let omega_chars = omega_text.trim().chars().count();
    let omega_label = show_omega.then(|| vector_label(omega_mode, omega_text, "ω")).flatten();
    let omega_below = positions > 1 || second_body || mark != LABEL_NONE || show_angle
        || (omega_mode == LABEL_TEXT && omega_chars > 2);
    let omega_key_height = if omega_below && omega_label.is_some() { 22.0 * lab } else { 0.0 };
    let label_below = positions > 1 || second_body || long_mark_label || show_omega || show_angle;
    let mark_label = (mark != LABEL_NONE)
        .then(|| measure_label(p, mark, 13.0 * lab, if label_below { 225.0 } else { 95.0 }))
        .flatten();
    let mark_key_height = if label_below && mark_label.is_some() { 22.0 * lab } else { 0.0 };
    let readout_clearance = if surroundings == TURNTABLE { 16.0 } else { 0.0 };
    let rows_y0 = ROWS_Y0 + (lab - 1.0) * 26.0 + readout_clearance;
    let w = (W * (1.0 + 1.1 * (lab - 1.0))).max(W);
    let (sin, cos) = first_angle.sin_cos();
    let anchor = if cos > 0.42 { "start" } else if cos < -0.42 { "end" } else { "middle" };
    let label_width = inline_label.map_or(0.0, |name| {
        body_font * (1.02 * name.chars().count() as f64 + if second_body { 1.2 } else { 0.3 })
    });
    // The velocity label can sit outside the rim. Keep the full object label beyond it.
    let edge = R + if lettered { 49.0 } else { 45.0 };
    let inward_x = if anchor == "middle" { label_width * cos.abs() / 2.0 } else { 0.0 };
    let inward_y = body_font * 0.65 * sin.abs();
    let label_radius = (R + if lettered { 63.0 } else { 36.0 }).max(edge + inward_x + inward_y + 6.0);
    let label_x = CX + label_radius * cos;
    let label_y = CY - label_radius * sin + body_font * 0.34;
    let (left, right, top, label_clearance) = if inline_label.is_some() {
        let extent_left = match anchor { "end" => label_width, "middle" => label_width / 2.0, _ => 0.0 };
        let extent_right = label_width - extent_left;
        (
            (extent_left - label_x + 10.0).max(0.0),
            (label_x + extent_right + 10.0 - w).max(0.0),
            (body_font + 8.0 - label_y).max(0.0),
            (label_y + body_font + 12.0 - (rows_y0 + letter_clearance - 16.0 * lab)).max(0.0),
        )
    } else { (0.0, 0.0, 0.0, 0.0) };
    let shifted = left > 0.0 || top > 0.0;
    let mut object_key = Vec::new();
    if let Some(name) = &body_label {
        if inline_label.is_none() {
            let role = if second_body { "Outer object" } else { "Object" };
            object_key.extend(object_key_lines(name, role, second_body.then_some(1), w, body_font));
        }
        if second_body {
            object_key.extend(object_key_lines(name, "Inner object", Some(2), w, body_font));
        }
    }
    let object_key_height = object_key.len() as f64 * 22.0 * lab;
    let keys = mark_key_height + omega_key_height + angle_key_height + object_key_height;
    let height = rows_y0 + letter_clearance + label_clearance + keys + 3.0 * ROW_H * lab + 8.0;
    let mut d = Doc::new(w + left + right, height + top);
    if shifted {
        d.raw(&format!(r#"<g transform="translate({left:.2},{top:.2})">"#));
    }
    let description = if positions == 1 {
        "A body on a circle with its tangential velocity and its centripetal acceleration"
    } else {
        "Equally spaced positions on a circular path with tangent velocity and inward acceleration"
    };
    d.describe("Circular motion", description);

    // Draw the surface behind the orbit and the motion vectors.
    let surface = if print { "#e9e9e9" } else { "#e7edf4" };
    match surroundings {
        TURNTABLE => {
            d.circle(CX, CY, R + 24.0, surface, ink, 1.6);
        }
        ROAD => {
            let half_width = 16.0;
            d.circle(CX, CY, R, "none", surface, 2.0 * half_width);
            d.circle(CX, CY, R + half_width, "none", ink, 1.4);
            d.circle(CX, CY, R - half_width, "none", ink, 1.4);
        }
        _ => {}
    }
    if matches!(surroundings, STRING | TURNTABLE | ROAD) {
        d.raw(&format!(r#"<circle cx="{CX:.2}" cy="{CY:.2}" r="{R:.2}" fill="none" stroke="{path}" stroke-width="1.6" stroke-dasharray="6 4"/>"#));
    } else {
        d.circle(CX, CY, R, "none", path, 1.6);
    }
    d.circle(CX, CY, 2.5, ink, ink, 0.0);

    let acceleration = acceleration_label(p, "a");
    let show_force = p.b("show_inward_force");
    let force_label = vector_label(p.s("inward_force_lab_mode"), p.s("inward_force_lab"), RADIAL_FORCE);
    let force_color = if print { "#111111" } else { "#13776b" };
    // The original top view pointed clockwise, including figures saved before this control.
    let direction = if p.s("top_direction") == CCW { -1.0 } else { 1.0 };
    let first_body = (CX + R * first_angle.cos(), CY - R * first_angle.sin());
    if show_angle {
        let radius = if second_body { 18.0 } else if acceleration_blank { 14.0 }
            else if surroundings == STRING && positions > 1 && show_omega { 34.0 } else { 28.0 };
        // The reference ray only needs to extend beyond the arc, clear of the motion labels.
        d.raw(&format!(r#"<line x1="{CX:.2}" y1="{CY:.2}" x2="{:.2}" y2="{CY:.2}" stroke="{path}" stroke-width="1.2" stroke-dasharray="3 2"/>"#, CX + radius + 5.0));
        if surroundings != STRING && mark != RADIUS && first_degrees < 360.0 {
            d.line(CX, CY, first_body.0, first_body.1, path, 1.3);
        }
        if first_degrees == 360.0 {
            d.circle(CX, CY, radius, "none", ink, 1.3);
        } else {
            d.arc(CX, CY, radius, 0.0, first_degrees, ink, 1.3);
        }
        if let Some(markup) = angle_label.as_deref().filter(|_| !angle_below) {
            let label_angle = if first_degrees < 35.0 { -24.0_f64.to_radians() } else { first_angle / 2.0 };
            let (sin, cos) = label_angle.sin_cos();
            let distance = if markup == BLANK { 74.0 } else { 60.0 + 8.0 * angle_chars.saturating_sub(1) as f64 };
            let font = 13.0 * lab;
            d.raw(&text_markup(CX + distance * cos, CY - distance * sin + 0.34 * font, font, "middle", ink, markup));
        }
    }
    if show_omega {
        let spokes = if surroundings == STRING { positions } else { 1 };
        let radius = if second_body { 11.0 } else if spokes > 1 { 24.0 }
            else if show_angle && acceleration_blank { 8.0 } else { 16.0 };
        let (offset, sweep) = if spokes > 1 || show_angle {
            let datum = show_angle.then(|| (-first_degrees).rem_euclid(360.0));
            circulation_between_rays(spokes, mark, datum)
        } else {
            // Leave gaps where a measurement crosses the center.
            let sweep = match mark { DIAMETER => 140.0, RADIUS => 200.0, _ => 240.0 };
            (180.0, sweep)
        };
        let mid = first_angle.to_degrees() + offset;
        circulation(&mut d, (CX, CY), radius, mid, sweep, direction, ink);
        if let Some(markup) = omega_label.as_deref().filter(|_| !omega_below) {
            let (sin, cos) = mid.to_radians().sin_cos();
            let distance = if markup == BLANK { 48.0 } else { 32.0 + 11.0 * omega_chars.saturating_sub(1) as f64 };
            let font = 13.0 * lab;
            d.raw(&text_markup(CX + distance * cos, CY - distance * sin + 0.34 * font, font, "middle", ink, markup));
        }
    }
    if mark != LABEL_NONE {
        let (angle, start, end) = if mark == RADIUS {
            (first_angle, (CX, CY), first_body)
        } else {
            let angle = first_angle + std::f64::consts::FRAC_PI_2;
            let (dy, dx) = angle.sin_cos();
            (angle, (CX - R * dx, CY + R * dy), (CX + R * dx, CY - R * dy))
        };
        d.dim_line(start.0, start.1, end.0, end.1, "", 0.0, path, 1.2);
        if let Some((markup, fs)) = mark_label.as_ref().filter(|_| !label_below) {
            let along = if mark == RADIUS { 23.0 } else { 35.0 };
            let xy = (CX + along * angle.cos(), CY - along * angle.sin());
            // Put the radius label on the other side of the shaft from acceleration.
            let side = if mark == DIAMETER { 1.0 } else if show_force { -direction } else { direction };
            shaft_label(&mut d, xy, angle, (side * angle.sin(), side * angle.cos()), *fs, ink, markup, VectorNotation::Plain);
        }
    }
    let step = std::f64::consts::TAU / positions as f64;
    let object_scales: &[f64] = if second_body { &[1.0, 0.5] } else { &[1.0] };
    // Leave space between the outer acceleration arrow and the inner object.
    let outer_acceleration_length = if second_body { 40.0 } else { 54.0 };
    for index in 0..positions {
        let th = first_angle - direction * step * index as f64;
        let (ux, uy) = (th.cos(), -th.sin());
        let body = (CX + R * ux, CY + R * uy);
        let (tx, ty) = (-uy * direction, ux * direction);

        match surroundings {
            STRING => { d.line(CX, CY, body.0, body.1, ink, 1.5); }
            TURNTABLE | ROAD => {}
            _ if positions == 1 && mark != RADIUS && !show_angle => {
                // Stop the dashed radius at the arrowhead so it reads separately from acceleration.
                let rad_end = (body.0 - ux * outer_acceleration_length, body.1 - uy * outer_acceleration_length);
                d.raw(&format!(r##"<line x1="{CX:.2}" y1="{CY:.2}" x2="{:.2}" y2="{:.2}" stroke="{path}" stroke-width="1.2" stroke-dasharray="6 4"/>"##, rad_end.0, rad_end.1));
            }
            _ => {}
        }

        let show_labels = index == 0 || positions <= 4;
        for (object, &scale) in object_scales.iter().enumerate() {
            let point = (CX + R * ux * scale, CY + R * uy * scale);
            let vlen = 62.0 * scale;
            let alen = outer_acceleration_length * scale;
            let label = |name: &str| {
                if second_body {
                    format!(r#"{name}<tspan font-size="75%" baseline-shift="sub">{}</tspan>"#, object + 1)
                } else {
                    name.into()
                }
            };

            let tip = (point.0 + tx * vlen, point.1 + ty * vlen);
            if show_velocity {
                d.arrow(point.0, point.1, tip.0, tip.1, vel, 2.2);
                if let Some(text) = velocity_text.as_deref().filter(|_| show_labels) {
                    let markup = if p.s("velocity_lab_mode") == LABEL_BLANK { text.into() } else { label(&svg::esc(text)) };
                    if custom_velocity_text(text) {
                        // Keep the text outside the ring of bodies when other snapshots share the diagram.
                        let sign = if tip.0 < CX { -1.0 } else { 1.0 };
                        let edge_x = if positions > 1 || second_body {
                            let extent = R.hypot(62.0);
                            if sign < 0.0 { tip.0.min(CX - extent) } else { tip.0.max(CX + extent) }
                        } else if sign < 0.0 {
                            tip.0.min(point.0)
                        } else {
                            tip.0.max(point.0)
                        };
                        let font = 12.0 * lab;
                        let mut y = tip.1;
                        if object == 1 {
                            let outer_tip_y = CY + 2.0 * (tip.1 - CY);
                            let clearance = 1.4 * font;
                            if (tip.1 - outer_tip_y).abs() < clearance {
                                y = outer_tip_y + if tip.1 < CY { clearance } else { -clearance };
                            }
                        }
                        d.raw(&custom_velocity_label(edge_x, y.min(rows_y0 - 34.0 * lab), sign, w, font, vel, text, &markup, notation));
                    } else {
                        let desired_y = tip.1 + ty * 9.0 + uy * 12.0 + 4.0;
                        let vy = desired_y.min(rows_y0 - 30.0 * lab);
                        let vx = if notation == VectorNotation::Arrow && markup != BLANK && vy < desired_y {
                            // At the bottom, the readout limits vertical clearance from the tip.
                            let side = if tx.abs() > 0.2 { tx.signum() } else { ux.signum() };
                            tip.0 + side * (13.0 * lab + 6.0)
                        } else {
                            tip.0 + tx * 9.0 + ux * 12.0
                        };
                        d.raw(&notation.label(vx, vy, 12.0 * lab, "middle", vel, &markup));
                    }
                }
            }

            if show_force {
                let length = 0.78 * alen;
                d.arrow(point.0, point.1, point.0 - ux * length, point.1 - uy * length, force_color, 2.2);
                if let Some(markup) = force_label.as_deref().filter(|_| show_labels) {
                    let x = point.0 - ux * length * 0.58;
                    let y = point.1 - uy * length * 0.58;
                    let text = if markup == BLANK { markup.into() } else { label(markup) };
                    let chars = p.s("inward_force_lab").trim().chars().count().min(14) as f64;
                    let available = if chars > 0.0 { length + 4.0 } else { length + 18.0 };
                    let fs = (12.0 * lab).min(available / (0.67 * chars + 1.0));
                    shaft_label(&mut d, (x, y), th, (-tx, -ty), fs, force_color, &text, notation);
                }
            }

            if acceleration_visible(p) {
                let (acc_x, acc_y) = if show_force {
                    (point.0 - scale * (19.0 * tx + 5.0 * ux), point.1 - scale * (19.0 * ty + 5.0 * uy))
                } else {
                    point
                };
                let alen = if show_force && positions >= 5 { 0.85 * alen } else { alen };
                d.arrow(acc_x, acc_y, acc_x - ux * alen, acc_y - uy * alen, acc, 2.2);
                if let Some(markup) = acceleration.as_deref().filter(|_| show_labels) {
                    let markup = if markup == BLANK { markup.into() } else { label(markup) };
                    let inner_with_mark = second_body && object == 1 && (show_omega || show_angle);
                    if inner_with_mark && show_angle && !show_omega && markup == BLANK {
                        // Leave room for the angle arc and keep the answer line horizontal.
                        let half_width = 12.0 * lab;
                        let offset = 9.0 + half_width * tx.abs();
                        let x = acc_x - ux * alen * 0.45 - tx * offset;
                        let y = acc_y - uy * alen * 0.45 - ty * offset;
                        d.line(x - half_width, y, x + half_width, y, acc, 1.15);
                    } else if inner_with_mark || (!p.s("acceleration_lab").trim().is_empty() && markup != BLANK) {
                        let fraction = if show_force { 0.68 } else { 0.45 };
                        let clearance = if inner_with_mark && !show_force { 8.0 } else { 0.0 };
                        let x = acc_x - ux * alen * fraction - tx * clearance;
                        let y = acc_y - uy * alen * fraction - ty * clearance;
                        let chars = p.s("acceleration_lab").trim().chars().count().min(14) as f64;
                        let available = if show_force { alen * 0.9 } else { alen + 18.0 };
                        let fs = if markup == BLANK { 11.0 * lab } else { (12.0 * lab).min(available / (chars * 0.65 + 1.0)) };
                        // Keep labels beside their shafts when the center carries angle marks.
                        shaft_label(&mut d, (x, y), th, (tx, ty), fs, acc, &markup, notation);
                    } else {
                        let label_distance = if second_body && object == 0 { alen * 0.65 } else { alen + 12.0 };
                        let mid = (acc_x - ux * label_distance, acc_y - uy * label_distance);
                        let offset = if show_force { -11.0 } else { 11.0 };
                        d.raw(&notation.label(mid.0 + tx * offset, mid.1 + ty * offset + 4.0, 12.0 * lab, "middle", acc, &markup));
                    }
                }
            }
            draw_object(&mut d, p, point, 5.0, 90.0 - th.to_degrees(), (ink, ink, 0.0));
        }
        if lettered {
            let r = R + 36.0;
            letter_position(&mut d, (CX + r * ux, CY + r * uy), index as usize, 13.0 * lab, ink);
        }
    }

    if let Some(name) = inline_label {
        let markup = if second_body { indexed_object_label(name, 1) } else { svg::esc(name) };
        d.raw(&text_markup(label_x, label_y, body_font, anchor, ink, &markup));
    }
    let rows_y0 = rows_y0 + letter_clearance + label_clearance;
    if let Some((markup, fs)) = mark_label.as_ref().filter(|_| label_below) {
        // Reserve room for the label when it would compete with the motion vectors.
        let y = rows_y0 - 16.0 * lab;
        d.dim_line(24.0, y - 4.0, 49.0, y - 4.0, "", 0.0, path, 1.2);
        d.raw(&text_markup(59.0, y, *fs, "start", ink, markup));
    }
    if let Some(markup) = omega_label.as_deref().filter(|_| omega_below) {
        let y = rows_y0 - 16.0 * lab + mark_key_height;
        circulation(&mut d, (36.5, y - 5.0), 6.0, 180.0, 240.0, direction, ink);
        d.raw(&text_markup(59.0, y, 13.0 * lab, "start", ink, markup));
    }
    if let Some(markup) = angle_label.as_deref().filter(|_| angle_below) {
        let y = rows_y0 - 16.0 * lab + mark_key_height + omega_key_height;
        let vertex = (27.0, y - 2.0);
        d.line(vertex.0, vertex.1, 46.0, vertex.1, path, 1.2);
        d.line(vertex.0, vertex.1, 42.0, vertex.1 - 10.0, path, 1.2);
        d.arc(vertex.0, vertex.1, 11.0, 0.0, 33.7, ink, 1.3);
        d.raw(&text_markup(59.0, y, 13.0 * lab, "start", ink, markup));
    }
    let object_key_y = rows_y0 - 16.0 * lab + mark_key_height + omega_key_height + angle_key_height;
    draw_object_key(&mut d, &object_key, object_key_y, 22.0 * lab, body_font, ink);
    let rows_y0 = rows_y0 + keys;
    // the givens, always printed
    let givens = format!("m = {} kg,  r = {} m,  v = {} m/s", num(m, 2), num(r, 2), num(v, 2));
    let givens = if second_body { format!("Outer object ({givens})") } else { givens };
    d.raw(&text_el(24.0, rows_y0 - 16.0 * lab, 12.5 * lab, "start", ink, &givens));

    // the readout
    let rows = [
        if ans { format!("Centripetal acceleration  {} m/s\u{b2}", q(a, dec)) } else { format!("Centripetal acceleration  {BLANK} m/s\u{b2}") },
        if ans { format!("Centripetal force  {} N", q(fcent, dec)) } else { format!("Centripetal force  {BLANK} N") },
        if ans { format!("Angular speed  {} rad/s,  period {} s", q(omega, dec), q(period, dec)) } else { format!("Angular speed  {BLANK} rad/s,  period {BLANK} s") },
    ];
    for (i, line) in rows.iter().enumerate() {
        d.raw(&format!(
            r##"<text x="24.00" y="{:.2}" font-size="{}" text-anchor="start" font-family="Noto Sans, Liberation Sans, DejaVu Sans, Arial, sans-serif" fill="{}">{}</text>"##,
            rows_y0 + i as f64 * ROW_H * lab,
            ROW_FS * lab,
            ink,
            svg::esc(line)
        ));
    }

    if shifted {
        d.raw("</g>");
    }
    (d.finish(), Report { accel: a, force: fcent, period, body: (first_body.0 + left, first_body.1 + top) })
}

fn render_vertical(p: &Params) -> String {
    let (m, r, v) = given(p);
    let f = vertical_forces(p);
    let (draw_top, draw_bottom) = vertical_positions(p);
    let draw_side = draw_vertical_side(p);
    let side_force = m * f.acceleration;
    let surface = p.s("vertical_surface");
    let on_track = is_track_surface(surface);
    let hill = surface == HILL;
    let show_forces = forces_visible(p);
    let gravity_markup = gravity_label(p);
    let support_markup = if on_track {
        vector_label(p.s("normal_lab_mode"), p.s("normal_lab"), NORMAL_LABEL)
    } else {
        tension_label(p)
    };
    let support_text = p.s(if on_track { "normal_lab" } else { "tension_lab" });
    let show_velocity = velocity_visible(p);
    let velocity_text = velocity_label(p);
    let acceleration = acceleration_label(p, RADIAL_ACCELERATION);
    let clockwise = p.s("direction") == CW;
    let lettered = p.b("position_letters");
    let body_label = object_label(p);
    let inline_label = body_label.as_deref().filter(|name| name.chars().count() <= 14);
    let print = p.s("style") == "Print";
    let answers = p.b(SHOW_ANSWERS);
    let dec = p.i("dec").clamp(1, 4);
    let lab = svg::label_factor(p.s("label_size"));
    let notation = VectorNotation::from_params(p);
    let (path, vel, acc, gravity, tension) = if print {
        (PATH_PRINT, VEL_PRINT, ACC_PRINT, "#444444", "#222222")
    } else {
        (PATH, VEL, ACC, "#80541c", "#13776b")
    };
    let readout = |label: &str, value: f64, unit: &str| {
        let value = if !answers {
            BLANK.into()
        } else if value > 0.0 && value < 0.0001 {
            format!("{value:.1e}")
        } else {
            q(value, dec)
        };
        format!("{label}  {value} {unit}")
    };
    let mut rows = vec![
        format!("m = {m} kg,  r = {r} m"),
        format!("v = {v} m/s,  g = {G} m/s²"),
        "Speed is local to each position. Arrow lengths are schematic.".into(),
        readout("Weight", f.weight, "N"),
        readout("Required centripetal acceleration", f.acceleration, "m/s²"),
    ];
    if draw_top {
        let label = match surface { HILL => "Normal force at the crest", LOOP => "Normal force at the top", _ => "Tension at the top" };
        rows.push(readout(label, f.top_tension.unwrap_or(0.0), "N"));
    }
    if draw_bottom {
        let label = if on_track { "Normal force at the bottom" } else { "Tension at the bottom" };
        rows.push(readout(label, f.bottom_tension, "N"));
    }
    if draw_side {
        let label = if on_track { "Normal force at the side" } else { "Tension at the side" };
        rows.push(readout(label, side_force, "N"));
    }
    if answers && draw_top && f.top_tension.is_none() {
        rows.push(contact_message(p).into());
    }

    let object_key_y = 355.0 + 12.0 * (lab - 1.0);
    let half_width = W / 2.0 + 230.0 * (lab - 1.0).max(0.0);
    let side_label_offset = if lettered { 43.0 } else { 20.0 };
    let fs = 13.0 * lab;
    let width = if let Some(name) = inline_label.filter(|_| draw_side && !draw_top && !draw_bottom) {
        let label_end = half_width + R + side_label_offset + fs * (1.02 * name.chars().count() as f64 + 0.3);
        (2.0 * half_width).max(label_end + 8.0)
    } else {
        2.0 * half_width
    };
    let object_key = body_label.as_deref().filter(|_| inline_label.is_none())
        .map(|name| object_key_lines(name, "Object", None, width, fs)).unwrap_or_default();
    let rows_y0 = object_key_y + object_key.len() as f64 * 22.0 * lab;
    let mut d = Doc::new(width, rows_y0 + (rows.len() - 1) as f64 * ROW_H * lab + 14.0);
    let center_y = if hill { CY + 65.0 } else { CY };
    let track_radius = if hill { R - 11.0 } else { R + 11.0 };
    match surface {
        LOOP => {
            d.describe("Vertical loop", "The track pushes toward the center when the body is in contact.");
            d.circle(half_width, CY, track_radius, "none", path, 2.4);
            d.circle(half_width, CY, 2.5, INK, INK, 0.0);
        }
        HILL | DIP => {
            d.describe(if hill { "Motion over a crest" } else { "Motion through a dip" },
                "A circular section of track with the body at its crest or trough.");
            let dx = track_radius * 0.82;
            let dy = (track_radius * track_radius - dx * dx).sqrt();
            let y = if hill { center_y - dy } else { center_y + dy };
            let x1 = half_width - dx;
            let x2 = half_width + dx;
            let sweep = u8::from(hill);
            d.raw(&format!(r#"<path d="M {x1:.2} {y:.2} A {track_radius} {track_radius} 0 0 {sweep} {x2:.2} {y:.2}" fill="none" stroke="{path}" stroke-width="2.4" stroke-linecap="round"/>"#));
        }
        _ => {
            let description = if draw_side {
                "A vertical circle with a side position. Gravity points down and tension points toward the pivot when the string is taut."
            } else if p.s("object_shape") == BLOCK {
                "A block shown at the top or bottom of a vertical circle. Gravity points down and tension, when present, points toward the pivot."
            } else {
                "A ball shown at the top or bottom of a vertical circle. Gravity points down and tension, when present, points toward the pivot."
            };
            d.describe("Vertical circular motion on a string", description);
            d.raw(&format!(r#"<circle cx="{half_width}" cy="{CY}" r="{R}" fill="none" stroke="{path}" stroke-width="1.6" stroke-dasharray="5 4"/>"#));
            d.circle(half_width, CY, 2.5, INK, INK, 0.0);
        }
    }

    // Use the same force-length scale at both positions, with a visible minimum for small forces.
    let max_force = if draw_bottom { f.bottom_tension } else { f.weight.max(f.top_tension.unwrap_or(0.0)) };
    let max_force = if draw_side { max_force.max(side_force) } else { max_force };
    let force_length = |n: f64| 17.0 + 62.0 * n / max_force;
    let mark = radius_mark(p);
    if mark != LABEL_NONE {
        let x = half_width;
        if matches!(surface, HILL | DIP) {
            let body_y = center_y + if hill { -R } else { R };
            d.circle(x, center_y, 2.5, path, path, 0.0);
            d.dim_line(x, center_y, x, body_y, "", 0.0, path, 1.2);
            if let Some((markup, size)) = measure_label(p, mark, fs, 72.0) {
                let y = center_y + 0.36 * (body_y - center_y);
                d.raw(&text_markup(x + 27.0, y, size, "start", INK, &markup));
            }
        } else {
            // The horizontal ray to Side already carries the string and radial force.
            let angle = if mark == DIAMETER && draw_side { -20.0_f64.to_radians() } else { 0.0 };
            let (dy, dx) = angle.sin_cos();
            let end = if mark == DIAMETER { (x + R * dx, CY - R * dy) } else { (x, CY) };
            d.dim_line(x - R * dx, CY + R * dy, end.0, end.1, "", 0.0, path, 1.2);
            if let Some((markup, size)) = measure_label(p, mark, fs, 86.0) {
                let label_x = x - R * dx / 2.0;
                let label_y = CY + R * dy / 2.0;
                shaft_label(&mut d, (label_x, label_y), angle, (dy, dx), size, INK, &markup, VectorNotation::Plain);
            }
        }
    }
    for (at_top, drawn, pull, position) in [(true, draw_top, f.top_tension, TOP), (false, draw_bottom, Some(f.bottom_tension), BOTTOM)] {
        if !drawn {
            continue;
        }
        let x = half_width;
        let inward = if at_top { 1.0 } else { -1.0 };
        let y = center_y - inward * R;
        let tangent = if clockwise { inward } else { -inward };
        d.raw(&format!("<g><title>{position}</title>"));
        // The slack case depicts the instant the string loses tension, with the bob still
        // one string length from the pivot. Its subsequent free motion is outside this diagram.
        if !on_track { d.line(x, y, x, CY, path, 1.6); }
        if show_velocity {
            d.arrow_with(x + tangent * 11.0, y, x + tangent * 65.0, y, vel, 2.2, "6 3", false);
            if let Some(text) = &velocity_text {
                if custom_velocity_text(text) {
                    d.raw(&custom_velocity_label(x + tangent * 65.0, y, tangent, 2.0 * half_width, fs, vel, text, &svg::esc(text), notation));
                } else {
                    d.raw(&notation.label(x + tangent * (69.0 + 6.0 * lab), y + fs * 0.32, fs, "middle", vel, &svg::esc(text)));
                }
            }
        }

        if show_forces {
            let gy = y + 8.0;
            let gl = force_length(f.weight);
            d.arrow(x - 8.0, gy, x - 8.0, gy + gl, gravity, 2.2);
            if let Some(markup) = &gravity_markup {
                d.raw(&notation.label(x - 16.0, gy + gl / 2.0 + fs * 0.32, fs, "end", gravity, markup));
            }
        }
        if let Some(pull) = pull {
            // Offset the force arrows to keep both shafts visible when both forces point down.
            if show_forces && pull > 0.0 {
                let force_direction = if hill { -inward } else { inward };
                let ty = y + force_direction * 8.0;
                let tl = force_length(pull);
                d.arrow(x + 8.0, ty, x + 8.0, ty + force_direction * tl, tension, 2.2);
                let label_y = ty + force_direction * tl / 2.0 + fs * 0.32;
                if let Some(markup) = &support_markup {
                    if matches!(markup.as_str(), "T" | NORMAL_LABEL) {
                        d.raw(&notation.label(x + 16.0, label_y, fs, "start", tension, markup));
                    } else {
                        let chars = support_text.trim().chars().count().min(14) as f64;
                        let size = fs.min((tl + 8.0) / (0.65 * chars + 1.0));
                        shaft_label(&mut d, (x + 8.0, ty + force_direction * tl / 2.0), std::f64::consts::FRAC_PI_2, (-1.0, 0.0), size, tension, markup, notation);
                    }
                }
            }
            if acceleration_visible(p) {
                let ax = x + inward * if hill { 106.0 } else { 58.0 };
                let ay = y + inward * 30.0;
                d.arrow_with(ax, ay, ax, ay + inward * 42.0, acc, 2.2, "6 3", false);
                if let Some(markup) = &acceleration {
                    let anchor = if at_top { "start" } else { "end" };
                    let x = ax + inward * 8.0;
                    let room = if at_top { 2.0 * half_width - x } else { x };
                    let size = acceleration_label_size(p, fs, room - 10.0);
                    d.raw(&notation.label(x, ay + inward * 21.0 + size * 0.32, size, anchor, acc, markup));
                }
            }
        }
        draw_object(&mut d, p, (x, y), 11.0, 0.0, ("#fff", INK, 2.0));
        if lettered {
            let index = if at_top { 0 } else { usize::from(draw_top) + usize::from(draw_side && clockwise) };
            let point = match (at_top, hill) {
                (true, true) => (x - 24.0, y - 16.0),
                (true, false) => (x, y - 23.0),
                _ => (x + 24.0, y + 24.0),
            };
            letter_position(&mut d, point, index, fs, INK);
        }
        if let Some(name) = inline_label.filter(|_| at_top || (!draw_top && !draw_side)) {
            let (lx, ly, anchor) = if hill {
                (x - 33.0, y - 26.0, "end")
            } else if at_top && lettered {
                (x + 20.0, y - 17.0, "start")
            } else if at_top {
                (x, y - 18.0, "middle")
            } else {
                (x + 42.0, y + 29.0, "start")
            };
            d.raw(&text_el(lx, ly, fs, anchor, INK, name));
        }
        d.raw("</g>");
    }
    if draw_side {
        let x = half_width + R;
        let y = center_y;
        let tangent = if clockwise { 1.0 } else { -1.0 };
        d.raw("<g><title>Side</title>");
        if !on_track { d.line(half_width, y, x, y, path, 1.6); }
        let vx = if on_track { x + 24.0 } else { x };
        if show_velocity {
            d.arrow_with(vx, y + tangent * 12.0, vx, y + tangent * 65.0, vel, 2.2, "6 3", false);
            if let Some(text) = &velocity_text {
                if custom_velocity_text(text) {
                    let label_y = if clockwise { y + 72.0_f64.max(24.0 + force_length(f.weight)) } else { y - 72.0 };
                    d.raw(&custom_velocity_label(vx, label_y, 1.0, 2.0 * half_width, fs, vel, text, &svg::esc(text), notation));
                } else {
                    d.raw(&notation.label(vx, y + tangent * (70.0 + fs * 0.65) + fs * 0.32, fs, "middle", vel, &svg::esc(text)));
                }
            }
        }

        if show_forces {
            let gx = x + 39.0;
            let gy = y + 14.0;
            let gl = force_length(f.weight);
            d.arrow(gx, gy, gx, gy + gl, gravity, 2.2);
            if let Some(markup) = &gravity_markup {
                let x = gx + 8.0;
                let size = fitted_gravity_label(p, fs, 2.0 * half_width - x - 8.0);
                d.raw(&notation.label(x, gy + gl / 2.0 + size * 0.32, size, "start", gravity, markup));
            }

            let tip = x - 12.0 - force_length(side_force);
            d.arrow(x - 12.0, y, tip, y, tension, 2.2);
            if let Some(markup) = support_markup.as_deref() {
                let chars = support_text.trim().chars().count().min(14) as f64;
                let size = if matches!(markup, "T" | NORMAL_LABEL) { fs } else { fs.min(78.0 / (0.75 * chars + 1.0)) };
                d.raw(&notation.label((x - 12.0 + tip) / 2.0, y - 8.0, size, "middle", tension, markup));
            }
        }

        if acceleration_visible(p) {
            let ay = y + 45.0;
            d.arrow_with(x - 34.0, ay, x - 76.0, ay, acc, 2.2, "6 3", false);
            if let Some(markup) = &acceleration {
                let size = acceleration_label_size(p, fs, 46.0);
                d.raw(&notation.label(x - 55.0, ay - 8.0, size, "middle", acc, markup));
            }
        }
        draw_object(&mut d, p, (x, y), 11.0, 0.0, ("#fff", INK, 2.0));
        if lettered {
            let index = usize::from(draw_top) + usize::from(draw_bottom && !clockwise);
            letter_position(&mut d, (x + 24.0, y), index, fs, INK);
        }
        if let Some(name) = inline_label.filter(|_| !draw_top && !draw_bottom) {
            d.raw(&text_el(x + side_label_offset, y + 0.34 * fs, fs, "start", INK, name));
        }
        d.raw("</g>");
    }
    draw_object_key(&mut d, &object_key, object_key_y, 22.0 * lab, fs, INK);
    for (i, row) in rows.iter().enumerate() {
        d.raw(&text_el(24.0, rows_y0 + i as f64 * ROW_H * lab, fs, "start", INK, row));
    }
    d.finish()
}

fn diagram_label(mode: &str, text: &str) -> Option<String> {
    match mode {
        LABEL_BLANK => Some(BLANK.into()),
        LABEL_TEXT => {
            let mut chars = text.trim().chars();
            let mut label: String = chars.by_ref().take(14).collect();
            if chars.next().is_some() {
                label.push('…');
            }
            (!label.is_empty()).then_some(label)
        }
        _ => None,
    }
}

fn velocity_visible(p: &Params) -> bool {
    !matches!(p.0.get("show_velocity"), Some(Value::B(false)))
}

fn velocity_label(p: &Params) -> Option<String> {
    let mode = p.s("velocity_lab_mode");
    let text = p.0.get("velocity_lab").map_or("v", |_| p.s("velocity_lab"));
    diagram_label(if mode.is_empty() { LABEL_TEXT } else { mode }, text)
}

fn acceleration_visible(p: &Params) -> bool {
    !matches!(p.0.get("show_acceleration"), Some(Value::B(false)))
}

fn acceleration_label_size(p: &Params, font: f64, room: f64) -> f64 {
    if p.s("acceleration_lab_mode") == LABEL_TEXT && !p.s("acceleration_lab").trim().is_empty() {
        let characters = p.s("acceleration_lab").trim().chars().count().min(15) as f64;
        font.min(room / (0.82 * characters + 1.0))
    } else {
        font
    }
}

fn acceleration_label(p: &Params, standard: &str) -> Option<String> {
    vector_label(p.s("acceleration_lab_mode"), p.s("acceleration_lab"), standard)
}

fn vector_label(mode: &str, text: &str, standard: &str) -> Option<String> {
    match mode {
        LABEL_NONE => None,
        LABEL_BLANK => Some(BLANK.into()),
        _ if text.trim().is_empty() => Some(standard.into()),
        _ => diagram_label(LABEL_TEXT, text).map(|text| svg::esc(&text)),
    }
}

fn shaft_label(d: &mut Doc, (x, y): (f64, f64), angle: f64, tangent: (f64, f64), fs: f64, ink: &str, markup: &str, notation: VectorNotation) {
    let degrees = (-angle.to_degrees() + 90.0).rem_euclid(180.0) - 90.0;
    let (sin, cos) = degrees.to_radians().sin_cos();
    let tangent_below = -sin * tangent.0 + cos * tangent.1 > 0.0;
    let baseline = if tangent_below { -6.0 } else { fs + 6.0 };
    d.raw(&format!(r#"<g transform="translate({x:.2},{y:.2}) rotate({degrees:.2})">"#));
    d.raw(&notation.label(0.0, baseline, fs, "middle", ink, markup));
    d.raw("</g>");
}

fn custom_velocity_text(text: &str) -> bool {
    text != "v" && text != BLANK
}

fn custom_velocity_label(
    tip_x: f64, tip_y: f64, sign: f64, width: f64, font: f64, ink: &str, text: &str, markup: &str, notation: VectorNotation,
) -> String {
    let x = tip_x + sign * 11.0;
    let (anchor, edge) = if sign > 0.0 { ("start", width - x) } else { ("end", x) };
    let size = font.min((edge - 8.0) / (text.chars().count() as f64 + 2.0));
    notation.label(x, tip_y + 0.32 * size, size, anchor, ink, markup)
}

fn forces_visible(p: &Params) -> bool {
    !matches!(p.0.get("show_forces"), Some(Value::B(false)))
}

fn gravity_label(p: &Params) -> Option<String> {
    vector_label(p.s("gravity_lab_mode"), p.s("gravity_lab"), WEIGHT_LABEL)
}

fn fitted_gravity_label(p: &Params, font: f64, room: f64) -> f64 {
    if p.s("gravity_lab_mode") == LABEL_TEXT && !p.s("gravity_lab").trim().is_empty() {
        let characters = p.s("gravity_lab").trim().chars().count().min(15) as f64;
        font.min(room / (0.9 * characters + 1.0))
    } else {
        font
    }
}

fn is_track_surface(surface: &str) -> bool {
    matches!(surface, LOOP | HILL | DIP)
}

fn has_tension(p: &Params) -> bool {
    p.s("setup") == CONICAL
        || (vertical(p) && !is_track_surface(p.s("vertical_surface")))
}

fn tension_label(p: &Params) -> Option<String> {
    vector_label(p.s("tension_lab_mode"), p.s("tension_lab"), "T")
}

fn render_conical(p: &Params) -> String {
    let (mass, radius, _) = given(p);
    let angle = if p.0.contains_key("pendulum_angle") {
        p.i("pendulum_angle").clamp(PENDULUM_ANGLE_MIN, PENDULUM_ANGLE_MAX)
    } else {
        PENDULUM_ANGLE_DEFAULT
    };
    let (sin, cos) = (angle as f64).to_radians().sin_cos();
    let print = p.s("style") == "Print";
    let lab = svg::label_factor(p.s("label_size"));
    let notation = VectorNotation::from_params(p);
    let dec = p.i("dec").clamp(1, 4);
    let (path, vel, acc, gravity, tension) = if print {
        (PATH_PRINT, VEL_PRINT, ACC_PRINT, "#444444", "#222222")
    } else {
        (PATH, VEL, ACC, "#80541c", "#13776b")
    };

    let width = W * lab.max(1.0);
    let pivot = (width / 2.0 - 30.0, 36.0);
    let string = 172.0;
    let orbit = string * sin;
    let orbit_depth = orbit * 0.22;
    let bob_radius = 9.0;
    let bob = (pivot.0 + orbit, pivot.1 + string * cos);
    let body_label = object_label(p);
    let fs = 13.0 * lab;
    let gravity_takes_space = forces_visible(p) && (p.s("gravity_lab_mode") == LABEL_BLANK
        || (p.s("gravity_lab_mode") == LABEL_TEXT && !p.s("gravity_lab").trim().is_empty()));
    let components = forces_visible(p) && p.b("tension_components");
    let show_radius = radius_mark(p) == RADIUS;
    let inline_label = body_label.as_deref()
        .filter(|name| name.chars().count() <= 14 && !components && !show_radius && !gravity_takes_space);
    let object_key = body_label.as_deref().filter(|_| inline_label.is_none())
        .map(|name| object_key_lines(name, "Object", None, width, fs)).unwrap_or_default();
    let object_key_y = bob.1 + 102.0;
    let rows_y = object_key_y + object_key.len() as f64 * 22.0 * lab;
    let velocity_text = velocity_label(p);
    let width = if let Some(text) = velocity_text.as_deref().filter(|text| velocity_visible(p) && custom_velocity_text(text)) {
        width.max(bob.0 + 55.0 + text.chars().count() as f64 * 13.0 * lab)
    } else {
        width
    };
    let mut d = Doc::new(width, rows_y + 2.0 * ROW_H * lab + 16.0);
    d.describe("Conical pendulum", "A suspended bob traces a horizontal circle around the vertical line through its pivot.");

    d.raw(&format!(r#"<ellipse cx="{:.2}" cy="{:.2}" rx="{orbit:.2}" ry="{:.2}" fill="none" stroke="{path}" stroke-width="1.6" stroke-dasharray="5 4"/>"#,
        pivot.0, bob.1, orbit_depth));
    d.raw(&format!(r#"<line x1="{:.2}" x2="{:.2}" y1="{:.2}" y2="{:.2}" stroke="{path}" stroke-width="1.2" stroke-dasharray="5 4"/>"#,
        pivot.0, pivot.0, pivot.1, bob.1));
    d.line(pivot.0 - 42.0, pivot.1, pivot.0 + 42.0, pivot.1, INK, 3.0);
    d.circle(pivot.0, bob.1, 2.5, path, path, 0.0);
    d.line(pivot.0, pivot.1, bob.0, bob.1, INK, 1.5);

    let radius_label_x = bob.0 - 12.0;
    let radius_label = show_radius.then(|| measure_label(p, RADIUS, fs, radius_label_x - 8.0)).flatten();
    if show_radius {
        // Dimension the same horizontal span below the orbit when the component uses its axis.
        let y = bob.1 + if components { orbit_depth + 5.0 } else { 0.0 };
        if components {
            d.line(pivot.0, bob.1, pivot.0, y, path, 0.8);
        }
        d.dim_line(pivot.0, y, bob.0, y, "", 0.0, path, 1.2);
        if let Some((markup, size)) = &radius_label {
            d.raw(&text_markup(radius_label_x, bob.1 + orbit_depth + size + 4.0, *size, "end", INK, markup));
        }
    }
    if let Some(label) = diagram_label(p.s("pend_angle_lab_mode"), p.s("pend_angle_lab")) {
        d.arc_dirs(pivot, (0.0, 1.0), (sin, cos), 34.0, INK, 1.3);
        d.raw(&text_el(pivot.0 - 11.0, pivot.1 + 38.0, fs, "end", INK, &label));
    }
    let length_top = if let Some(label) = diagram_label(p.s("pend_length_lab_mode"), p.s("pend_length_lab")) {
        let along = 0.36 * string;
        let offset = 12.0 + 3.0 * lab;
        let x = pivot.0 + along * sin + offset * cos;
        let y = pivot.1 + along * cos - offset * sin + fs * 0.32;
        d.raw(&text_el(x, y, fs, "start", INK, &label));
        Some(y - 0.86 * fs)
    } else {
        None
    };
    // The vertical component of the tension balances the weight on the same scale.
    let weight_len = 52.0;
    if forces_visible(p) {
        let tension_len = weight_len / cos;
        let tip = (bob.0 - sin * tension_len, bob.1 - cos * tension_len);
        if components {
            let guide = if print { "#888888" } else { "#758298" };
            d.raw(&format!(r#"<path d="M {:.2} {:.2} H {:.2} V {:.2}" fill="none" stroke="{guide}" stroke-width="1" stroke-dasharray="3 3"/>"#, bob.0, tip.1, tip.0, bob.1));
            // A shallow tilt leaves only a short part of the horizontal component outside the bob.
            let head = (0.75 * (bob.0 - tip.0 - bob_radius - 1.0)).min(9.0);
            let base = tip.0 + head;
            let half_height = 0.55 * head;
            d.raw(&format!(r#"<line x1="{:.2}" y1="{:.2}" x2="{base:.2}" y2="{:.2}" stroke="{guide}" stroke-width="1.6" stroke-dasharray="5 3" stroke-linecap="round"/>"#,
                bob.0, bob.1, bob.1));
            d.poly(&[(tip.0, bob.1), (base, bob.1 - half_height), (base, bob.1 + half_height)], guide, guide, 0.5);
            d.arrow_with(bob.0, bob.1, bob.0, tip.1, guide, 1.6, "5 3", false);
            if let Some(markup) = vector_label(p.s("tension_x_lab_mode"), p.s("tension_x_lab"), r#"T<tspan font-size="75%" baseline-shift="sub">x</tspan>"#) {
                let x = tip.0 - 7.0;
                let clearance = if radius_label.is_some() { 8.0 } else { 0.0 };
                let y = bob.1 + orbit_depth.max(44.0) + fs + 5.0 + clearance;
                let chars = p.s("tension_x_lab").trim().chars().count().min(14) as f64;
                let size = fs.min((x - 8.0) / (0.9 * chars + 1.0));
                d.raw(&notation.label(x, y, size, "end", guide, &markup));
            }
            if let Some(markup) = vector_label(p.s("tension_y_lab_mode"), p.s("tension_y_lab"), r#"T<tspan font-size="75%" baseline-shift="sub">y</tspan>"#) {
                let x = bob.0 + 10.0;
                let chars = p.s("tension_y_lab").trim().chars().count().min(14) as f64;
                let size = fs.min((width - x - 8.0) / (0.9 * chars + 1.0));
                d.raw(&notation.label(x, bob.1 - weight_len / 2.0, size, "start", guide, &markup));
            }
        }
        d.arrow(bob.0, bob.1, tip.0, tip.1, tension, 2.2);
        if let Some(markup) = tension_label(p) {
            let chars = p.s("tension_lab").trim().chars().count().min(14) as f64;
            let (x, y, anchor, room) = if components && notation == VectorNotation::Arrow
                && angle >= 45 && chars > 1.0 && markup != BLANK {
                // A long name stays above the projection and length label, away from the pivot.
                let x = tip.0 + 12.0;
                let y = length_top.map_or(tip.1 - 12.0, |top| (tip.1 - 12.0).min(top - 6.0));
                (x, y, "start", width - x)
            } else if components {
                let clearance = if notation == VectorNotation::Arrow && markup != BLANK { 0.42 * fs * sin / cos } else { 0.0 };
                let x = tip.0 - 10.0 - clearance;
                (x, tip.1 + fs * 0.32, "end", x)
            } else {
                let x = bob.0 - sin * 35.0 + 10.0;
                (x, bob.1 - cos * 35.0, "start", width - x)
            };
            let size = fs.min((room - 8.0) / (0.9 * chars + 1.0));
            d.raw(&notation.label(x, y, size, anchor, tension, &markup));
        }
        d.arrow(bob.0, bob.1, bob.0, bob.1 + weight_len, gravity, 2.2);
        if let Some(markup) = gravity_label(p) {
            if radius_label.is_some() {
                let x = bob.0 + 10.0;
                let size = fitted_gravity_label(p, fs, width - x - 8.0);
                d.raw(&notation.label(x, bob.1 + 23.0, size, "start", gravity, &markup));
            } else {
                d.raw(&notation.label(bob.0 - 10.0, bob.1 + 42.0, fs, "end", gravity, &markup));
            }
        }
    }

    if velocity_visible(p) {
        let velocity_x = bob.0 + 34.0;
        d.circle(velocity_x, bob.1, 8.0, "#fff", vel, 1.8);
        if p.s("pend_velocity_direction") == INTO_PAGE {
            for sign in [-1.0, 1.0] {
                d.line(velocity_x - 3.4, bob.1 - sign * 3.4, velocity_x + 3.4, bob.1 + sign * 3.4, vel, 1.6);
            }
        } else {
            d.circle(velocity_x, bob.1, 2.4, vel, vel, 0.0);
        }
        if let Some(text) = velocity_text {
            d.raw(&notation.label(velocity_x + 13.0, bob.1 + fs * 0.32, fs, "start", vel, &svg::esc(&text)));
        }
    }
    if acceleration_visible(p) {
        d.arrow_with(bob.0 + 68.0, bob.1 + 31.0, bob.0 + 16.0, bob.1 + 31.0, acc, 2.2, "6 3", false);
        if let Some(markup) = acceleration_label(p, RADIAL_ACCELERATION) {
            let custom = p.s("acceleration_lab_mode") == LABEL_TEXT && !p.s("acceleration_lab").trim().is_empty();
            let (x, anchor) = if custom { (bob.0 + 15.0, "start") } else { (bob.0 + 42.0, "middle") };
            let size = acceleration_label_size(p, fs, width - x - 10.0);
            d.raw(&notation.label(x, bob.1 + 37.0 + fs, size, anchor, acc, &markup));
        }
    }
    draw_object(&mut d, p, bob, bob_radius, 0.0, ("#fff", INK, 2.0));
    if let Some(name) = inline_label {
        d.raw(&text_el(bob.0 - 42.0, bob.1 + orbit_depth + fs + 5.0, fs, "end", INK, name));
    }
    draw_object_key(&mut d, &object_key, object_key_y, 22.0 * lab, fs, INK);

    let answer = |value| if p.b(SHOW_ANSWERS) { q(value, dec) } else { BLANK.into() };
    let speed = (radius * G * sin / cos).sqrt();
    let rows = [
        format!("m = {} kg,  r = {} m,  g = {G} m/s²,  string angle {angle}°", num(mass, 2), num(radius, 2)),
        format!("Orbital speed  {} m/s", answer(speed)),
        format!("String tension  {} N", answer(mass * G / cos)),
    ];
    for (i, row) in rows.iter().enumerate() {
        d.raw(&text_el(24.0, rows_y + i as f64 * ROW_H * lab, fs, "start", INK, row));
    }
    d.finish()
}

pub fn examples(id: &str) -> Option<Vec<Example>> {
    if id != ID { return None; }
    let f = |k: &'static str, v: f64| (k, Value::F(v));
    Some(vec![
        Example { name: "2 kg on a 1.5 m string at 6 m/s", params: vec![f("mass", 2.0), f("radius", 1.5), f("speed", 6.0)] },
        Example { name: "The same speed on a shorter string: more acceleration", params: vec![f("mass", 2.0), f("radius", 0.5), f("speed", 6.0)] },
        Example { name: "Twice the speed, four times the acceleration", params: vec![f("mass", 2.0), f("radius", 1.5), f("speed", 12.0)] },
        Example { name: "A heavy mass on a long string", params: vec![f("mass", 10.0), f("radius", 4.0), f("speed", 8.0)] },
        Example { name: "A slow small circle", params: vec![f("mass", 0.2), f("radius", 0.3), f("speed", 1.0)] },
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def() -> FigureDef { registry().into_iter().find(|d| d.id == ID).unwrap() }
    fn with(list: &[(&'static str, Value)]) -> Params {
        let d = def();
        let mut p = Params::defaults(&(d.params)());
        for (k, v) in list { p.0.insert(k.to_string(), v.clone()); }
        p.normalize(&(d.params)(), false);
        p
    }
    fn f(k: &'static str, v: f64) -> (&'static str, Value) { (k, Value::F(v)) }
    fn s(k: &'static str, v: &str) -> (&'static str, Value) { (k, Value::S(v.to_string())) }
    fn b(k: &'static str, v: bool) -> (&'static str, Value) { (k, Value::B(v)) }
    fn render_of(list: &[(&'static str, Value)]) -> String { (def().render)(&with(list)) }

    fn texts(svg: &str) -> String {
        let mut out = String::new();
        let mut rest = svg;
        while let Some(i) = rest.find("<text") {
            rest = &rest[i..];
            let Some(j) = rest.find('>') else { break };
            let body = &rest[j + 1..];
            let Some(k) = body.find("</text>") else { break };
            if !out.is_empty() { out.push('\n'); }
            out.push_str(&body[..k]);
            rest = &body[k..];
        }
        out
    }

    #[test]
    fn a_shallow_conical_orbit_keeps_the_custom_radius_label_at_the_selected_size() {
        let svg = render_of(&[
            s("setup", CONICAL),
            ("pendulum_angle", Value::I(PENDULUM_ANGLE_MIN)),
            s("radius_mark", RADIUS),
            s("radius_mark_lab", "Orbit radius"),
            s("label_size", "Large"),
        ]);
        let doc = roxmltree::Document::parse(&svg).unwrap();
        let label = doc.descendants().find(|n| n.has_tag_name("text") && n.text() == Some("Orbit radius")).unwrap();
        let font: f64 = label.attribute("font-size").unwrap().parse().unwrap();
        assert_eq!(font, 13.0 * svg::label_factor("Large"));
    }

    #[test]
    fn a_full_turn_marks_a_circle_inside_the_two_body_turntable() {
        let svg = render_of(&[
            s("surroundings", TURNTABLE),
            b("second_body", true),
            f("angle", 360.0),
            b("first_angle_mark", true),
        ]);
        assert!(svg.contains(r#"<circle cx="235.00" cy="150.00" r="18.00" fill="none""#));
    }

    #[test]
    fn custom_object_labels_preserve_the_complete_text() {
        let name = "Accelerometer cart";
        for setup in [TOP_VIEW, VERTICAL, CONICAL] {
            let svg = render_of(&[s("setup", setup), s("object_lab_mode", LABEL_TEXT), s("object_lab", name)]);
            assert!(texts(&svg).contains(name), "{setup}");
        }
    }

    #[test]
    fn the_defaults_are_the_textbook_formulas() {
        let (a, fcent, omega, period) = derived(&with(&[]));
        // v^2/r = 36/1.5 = 24, F = 2 x 24 = 48, omega = 6/1.5 = 4, T = 2 pi r / v
        assert!((a - 24.0).abs() < 1e-9, "{a}");
        assert!((fcent - 48.0).abs() < 1e-9, "{fcent}");
        assert!((omega - 4.0).abs() < 1e-9, "{omega}");
        assert!((period - 2.0 * std::f64::consts::PI * 1.5 / 6.0).abs() < 1e-9, "{period}");
    }

    #[test]
    fn the_force_is_the_mass_times_the_acceleration() {
        for (m, r, v) in [(2.0, 1.5, 6.0), (10.0, 4.0, 8.0), (0.2, 0.3, 1.0), (20.0, 0.2, 30.0)] {
            let p = with(&[f("mass", m), f("radius", r), f("speed", v)]);
            let (a, fcent, omega, period) = derived(&p);
            assert!((fcent - m * a).abs() < 1e-9, "{m} {r} {v}");
            // the period is one turn at the angular speed
            assert!((period * omega - 2.0 * std::f64::consts::PI).abs() < 1e-9, "{m} {r} {v}: {period} x {omega}");
        }
    }

    #[test]
    fn doubling_the_speed_quadruples_the_acceleration() {
        let slow = derived(&with(&[f("speed", 6.0)]));
        let fast = derived(&with(&[f("speed", 12.0)]));
        assert!((fast.0 - 4.0 * slow.0).abs() < 1e-9, "{} vs {}", fast.0, slow.0);
    }

    #[test]
    fn the_body_is_on_the_circle() {
        for deg in [0.0, 45.0, 90.0, 180.0, 270.0, 359.0] {
            let rep = build(&with(&[f("angle", deg)])).1;
            let (dx, dy) = (rep.body.0 - CX, CY - rep.body.1);
            assert!((dx.hypot(dy) - R).abs() < 1e-6, "{deg}: not on the rim");
            // atan2 reports -90 rather than 270, so compare the angles as a turn
            let turn = (dy.atan2(dx).to_degrees() - deg).rem_euclid(360.0);
            assert!(turn < 1e-6 || turn > 360.0 - 1e-6, "{deg}: wrong angle ({turn} off)");
        }
    }

    #[test]
    fn top_view_draws_each_requested_position() {
        for positions in 1..=MAX_POSITIONS {
            let p = with(&[("positions", Value::I(positions))]);
            let svg = build(&p).0;
            assert_eq!(svg.matches("r=\"5.00\"").count(), positions as usize);
            let labels = if positions <= 4 { positions as usize } else { 1 };
            assert_eq!(svg.matches(">v</text>").count(), labels);
            assert_eq!(svg.matches(">a</text>").count(), labels);
        }
    }

    #[test]
    fn top_view_direction_reverses_only_the_tangent_vector() {
        let key = "top_direction";
        let clockwise = render_of(&[f("angle", 0.0), s(key, CW)]);
        let counterclockwise = render_of(&[f("angle", 0.0), s(key, CCW)]);
        assert!(clockwise.contains(r#"x1="340.00" y1="150.00" x2="340.00" y2="203.00""#));
        assert!(counterclockwise.contains(r#"x1="340.00" y1="150.00" x2="340.00" y2="97.00""#));
        let inward = r#"x1="340.00" y1="150.00" x2="295.00" y2="150.00""#;
        assert!(clockwise.contains(inward) && counterclockwise.contains(inward));
    }

    #[test]
    fn the_inner_turntable_object_has_half_the_radius_and_velocity() {
        let svg = render_of(&[s("surroundings", TURNTABLE), f("angle", 0.0), b("second_body", true)]);
        assert!(svg.contains(r#"<circle cx="340.00" cy="150.00" r="5.00""#));
        assert!(svg.contains(r#"<circle cx="287.50" cy="150.00" r="5.00""#));
        assert!(svg.contains(r#"<polygon points="340.00,212.00 "#));
        assert!(svg.contains(r#"<polygon points="287.50,181.00 "#));
        assert_eq!(render_of(&[b("second_body", true)]), render_of(&[]));
    }

    #[test]
    fn the_answers_are_blank_on_the_student_copy() {
        let stu = texts(&render_of(&[b(SHOW_ANSWERS, false)]));
        assert!(stu.contains("Centripetal acceleration  _____ m/s\u{b2}"), "{stu}");
        assert!(stu.contains("Centripetal force  _____ N"), "{stu}");
        assert!(!stu.contains("24"), "the acceleration is the answer: {stu}");
        // the givens stay
        assert!(stu.contains("m = 2 kg"), "{stu}");
        let key = texts(&render_of(&[b(SHOW_ANSWERS, true)]));
        assert!(key.contains("Centripetal acceleration  24"), "{key}");
        assert!(key.contains("Centripetal force  48"), "{key}");
    }

    /// A slow body on a wide circle has a small but real acceleration; it must not print as zero.
    #[test]
    fn a_small_derived_value_never_prints_as_zero() {
        for (m, r, v, dec) in [(2.0, 1.5, 0.2, 1i64), (0.1, 5.0, 0.2, 2), (20.0, 0.2, 30.0, 1)] {
            let l = [f("mass", m), f("radius", r), f("speed", v), ("dec", Value::I(dec)), b(SHOW_ANSWERS, true)];
            let t = texts(&render_of(&l));
            for line in t.lines().filter(|x| x.starts_with("Centripetal") || x.starts_with("Angular")) {
                assert!(!line.contains(" 0 ") && !line.contains(" 0\u{b2}") && !line.contains("period 0 "), "{m} {r} {v} dec {dec}: {line}");
            }
        }
    }

    /// The two vectors must stay at right angles, with the acceleration pointing at the centre, at every angle.
    #[test]
    fn the_vectors_keep_their_geometry() {
        for deg in [0.0, 40.0, 90.0, 135.0, 180.0, 225.0, 295.0, 359.0] {
            let rep = build(&with(&[f("angle", deg)])).1;
            let (bx, by) = rep.body;
            let (ux, uy) = ((bx - CX) / R, (by - CY) / R);
            let (tx, ty) = (-uy, ux);
            // the velocity is perpendicular to the radius
            assert!((ux * tx + uy * ty).abs() < 1e-9, "{deg}: not tangent");
            // the acceleration points from the body at the centre
            let a = (-ux, -uy);
            let to_centre = ((CX - bx) / R, (CY - by) / R);
            assert!((a.0 - to_centre.0).abs() < 1e-9 && (a.1 - to_centre.1).abs() < 1e-9, "{deg}: acceleration not radial");
        }
    }

    #[test]
    fn print_is_neutral_grey_only() {
        for surroundings in [OPEN_ORBIT, STRING, TURNTABLE, ROAD] {
            let svg = render_of(&[s("style", "Print"), b(SHOW_ANSWERS, true), s("surroundings", surroundings)]);
            let paints = super::super::census::non_grey_paints_within(&svg, 0);
            assert!(paints.is_empty(), "Print draws a hue for {surroundings}: {paints:?}");
        }
    }

    #[test]
    fn vertical_side_and_all_three_use_the_radial_support_force() {
        let mut p = with(&[s("setup", VERTICAL), s("position", SIDE)]);
        let side = render_vertical(&p);
        assert!(side.contains("<title>Side</title>") && !side.contains("<title>Top</title>"));
        assert!(side.contains("Tension at the side  48 N"));
        p.set_s("vertical_surface", LOOP);
        p.set_s("position", ALL_THREE);
        let all = render_vertical(&p);
        for point in [TOP, BOTTOM, SIDE] {
            assert!(all.contains(&format!("<title>{point}</title>")));
        }
        assert!(all.contains("Normal force at the side  48 N"));
        p.set_s("vertical_surface", HILL);
        assert!(!render_vertical(&p).contains("<title>Side</title>"));
    }

    #[test]
    fn hill_speed_and_contact_use_the_selected_givens() {
        let mut p = with(&[s("setup", VERTICAL), s("vertical_surface", HILL), f("speed", 12.0)]);
        assert_eq!(given(&p).2, 3.0);
        assert!(relevant("hill_speed", &p) && !relevant("speed", &p));
        assert!(render_vertical(&p).contains("Normal force at the crest  7.62 N"));
        assert!(warnings(&p).is_empty());
        p.set_f("radius", 0.5);
        assert_eq!(warnings(&p), vec![HILL_CONTACT.to_string()]);
        p.set_f("hill_speed", 2.0);
        assert!(warnings(&p).is_empty());
        p.set_f("radius", 1.5);
        p.set_f("hill_speed", (G * 1.5).sqrt());
        assert_eq!(vertical_forces(&p).top_tension, Some(0.0));
        p.set_s("vertical_surface", LOOP);
        assert_eq!(given(&p).2, 12.0);
        assert!(relevant("speed", &p) && !relevant("hill_speed", &p));
    }

    #[test]
    fn vertical_force_magnitudes_and_slack_threshold() {
        let near = |actual: f64, expected: f64| assert!((actual - expected).abs() < 1e-9, "{actual} vs {expected}");
        for (m, r, v, weight, top, bottom) in [
            (2.0, 1.5, 6.0, 19.62, 28.38, 67.62),
            (10.0, 4.0, 8.0, 98.1, 61.9, 258.1),
            (20.0, 0.2, 30.0, 196.2, 89803.8, 90196.2),
        ] {
            let p = with(&[f("mass", m), f("radius", r), f("speed", v)]);
            let forces = vertical_forces(&p);
            near(forces.weight, weight);
            near(forces.top_tension.unwrap(), top);
            near(forces.bottom_tension, bottom);
        }
        let at_speed = |v| with(&[s("setup", VERTICAL), f("radius", 1.0), f("speed", v)]);
        let threshold = 9.81_f64.sqrt();
        let at = at_speed(threshold);
        let below = at_speed(threshold - 0.000001);
        let above = at_speed(threshold + 0.000001);
        assert_eq!(vertical_forces(&below).top_tension, None);
        assert_eq!(vertical_forces(&at).top_tension, Some(0.0));
        near(vertical_forces(&at).bottom_tension, 39.24);
        assert!(vertical_forces(&above).top_tension.unwrap() > 0.0);
        assert!(warnings(&at).is_empty());
        assert_eq!(warnings(&below), [SLACK]);
        assert!(warnings(&above).is_empty());
        let mut bottom_only = below.clone();
        bottom_only.set_s("position", BOTTOM);
        assert!(warnings(&bottom_only).is_empty());
    }

    #[test]
    fn vertical_vectors_point_correctly_in_both_directions() {
        for (direction, top_dx) in [(CCW, -1.0), (CW, 1.0)] {
            let svg = render_of(&[s("setup", VERTICAL), s("direction", direction)]);
            let doc = roxmltree::Document::parse(&svg).unwrap();
            for (position, vertical_sign) in [(TOP, 1.0), (BOTTOM, -1.0)] {
                let group = doc.descendants().find(|n| n.has_tag_name("g") && n.first_child().and_then(|t| t.text()) == Some(position)).unwrap();
                let body = group.children().find(|n| n.has_tag_name("circle")).unwrap();
                assert_eq!(body.attribute("cy").unwrap().parse::<f64>().unwrap(), CY - R * vertical_sign);
                let delta = |label: &str| {
                    let text = group.children().find(|n| n.has_tag_name("text") && n.text() == Some(label)).unwrap();
                    let head = text.prev_sibling_element().unwrap();
                    assert!(head.has_tag_name("polygon"));
                    let shaft = head.prev_sibling_element().unwrap();
                    assert!(shaft.has_tag_name("line"));
                    let (tx, ty) = head.attribute("points").unwrap().split_whitespace().next().unwrap().split_once(',').unwrap();
                    let dx = tx.parse::<f64>().unwrap() - shaft.attribute("x1").unwrap().parse::<f64>().unwrap();
                    let dy = ty.parse::<f64>().unwrap() - shaft.attribute("y1").unwrap().parse::<f64>().unwrap();
                    let sign = |n: f64| if n == 0.0 { 0.0 } else { n.signum() };
                    (sign(dx), sign(dy), dy.abs())
                };
                let (dx, dy, _) = delta("v");
                assert_eq!((dx, dy), (top_dx * vertical_sign, 0.0));
                let (dx, dy, g_len) = delta("F");
                assert_eq!((dx, dy), (0.0, 1.0));
                let (dx, dy, t_len) = delta("T");
                assert_eq!((dx, dy), (0.0, vertical_sign));
                assert!(t_len > g_len, "at 6 m/s both tensions exceed weight");
                let (dx, dy, _) = delta("a");
                assert_eq!((dx, dy), (0.0, vertical_sign));
            }
        }
        let slack = render_of(&[s("setup", VERTICAL), s("position", TOP), s("label_size", "Medium"), f("speed", 0.2), b(SHOW_ANSWERS, true)]);
        let x = W / 2.0;
        let y = CY - R;
        assert!(slack.contains(&format!(r#"<line x1="{x:.2}" y1="{y:.2}" x2="{x:.2}" y2="{CY:.2}""#)));
        assert!(!slack.contains("<path") && slack.contains(SLACK));
        assert!(slack.contains("Tension at the top  0 N") && !slack.contains(">T</text>") && !slack.contains(">a<tspan"));
        let threshold_speed = 9.81_f64.sqrt();
        let threshold = render_of(&[s("setup", VERTICAL), s("position", TOP), f("radius", 1.0), f("speed", threshold_speed)]);
        assert!(!threshold.contains("<path") && !threshold.contains(">T</text>") && threshold.contains(">a<tspan"));
        assert!(threshold.contains(&format!("v = {threshold_speed} m/s")));
    }

    #[test]
    fn vertical_print_student_and_key_keep_the_diagram_and_givens() {
        let p = with(&[s("setup", VERTICAL), s("style", "Print"), s("label_size", "Large")]);
        let (student, key) = answer_pair(&def(), &p).unwrap();
        for (label, value) in [("Weight", "19.62 N"), ("Tension at the top", "28.38 N"), ("Tension at the bottom", "67.62 N"),
            ("Required centripetal acceleration", "24 m/s²")] {
            assert!(student.contains(&format!("{label}  _____")));
            assert!(key.contains(&format!("{label}  {value}")));
        }
        let drawing = |svg: &str| svg.split("</g>").take(2).collect::<Vec<_>>().join("</g>");
        assert_eq!(drawing(&student), drawing(&key));
        for svg in [student, key] {
            assert!(svg.contains("v = 6 m/s,  g = 9.81 m/s²"));
            assert!(super::super::census::non_grey_paints_within(&svg, 0).is_empty());
            assert!(to_png(&svg, 1.3).is_ok());
        }
        let mut slack = p;
        slack.set_f("speed", 0.2);
        let (student, key) = answer_pair(&def(), &slack).unwrap();
        assert!(!student.contains(SLACK) && key.contains(SLACK));
    }

    #[test]
    fn conical_string_tilt_moves_the_bob_and_updates_the_results() {
        let mut p = with(&[s("setup", CONICAL)]);
        let default = render_conical(&p);
        p.0.remove("pendulum_angle");
        assert_eq!(render_conical(&p), default);

        for (angle, orbit_px, speed, tension) in [
            (15, "44.52", "1.99", "20.31"),
            (60, "148.96", "5.05", "39.24"),
        ] {
            p.set_i("pendulum_angle", angle);
            let svg = render_conical(&p);
            assert!(svg.contains(&format!("rx=\"{orbit_px}\"")));
            assert!(svg.contains(&format!("string angle {angle}°")));
            assert!(svg.contains(&format!("Orbital speed  {speed} m/s")));
            assert!(svg.contains(&format!("String tension  {tension} N")));
        }
    }

    /// Writes every example (Colour, Print, student, key) to $VERSHION_PNG_DIR.
    #[test]
    fn circular_pngs() {
        let Ok(dir) = std::env::var("VERSHION_PNG_DIR") else { return };
        let mut cases: Vec<(String, Vec<(&'static str, Value)>)> = vec![
            ("default".into(), vec![]), ("large".into(), vec![s("label_size", "Large")]),
            ("vertical".into(), vec![s("setup", VERTICAL)]),
            ("conical".into(), vec![s("setup", CONICAL)]),
            ("vertical-slack".into(), vec![s("setup", VERTICAL), s("label_size", "Large"), f("speed", 0.2)]),
        ];
        for (i, (_, l)) in examples(ID).unwrap().into_iter().map(|e| (e.name.to_string(), e.params)).enumerate() { cases.push((format!("ex{i}"), l)); }
        for (tag, list) in cases {
            for (kind, extra) in [("colour", vec![]), ("print", vec![s("style", "Print")]), ("student", vec![b(SHOW_ANSWERS, false)]), ("key", vec![b(SHOW_ANSWERS, true)])] {
                let mut l = list.clone();
                l.extend(extra);
                let svg = render_of(&l);
                std::fs::write(format!("{dir}/circular-{tag}-{kind}.png"), to_png(&svg, 1.3).unwrap()).unwrap();
                if kind == "print" {
                    let (w, h, px) = to_rgba(&svg, 1.3).unwrap();
                    let buf: Vec<u8> = px.chunks(4).map(|c| { let a = c[3] as f64 / 255.0; let l = (0.299 * c[0] as f64 + 0.587 * c[1] as f64 + 0.114 * c[2] as f64) * a + 255.0 * (1.0 - a); if l < 0.66 * 255.0 { 0 } else { 255 } }).collect();
                    image::GrayImage::from_raw(w, h, buf).unwrap().save(format!("{dir}/circular-{tag}-print-bw66.png")).unwrap();
                }
            }
        }
    }
}
