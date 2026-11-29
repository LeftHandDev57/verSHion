use super::{fit_label_font, given_fmt, sig4, text_el, text_w, Doc, Params, Pt, Setup, MODES};

pub(crate) const KEY: &str = "data_table";
pub(super) const OPTIONS: [&str; 3] = ["Hidden", "Time and concentration", "Include transforms"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DataTable {
    Hidden,
    Concentration,
    Transforms,
}

impl DataTable {
    pub(super) fn from_params(params: &Params) -> Self {
        if params.s("mode") == MODES[2] {
            return Self::Hidden;
        }
        match params.s(KEY) {
            choice if choice == OPTIONS[1] => Self::Concentration,
            choice if choice == OPTIONS[2] => Self::Transforms,
            _ => Self::Hidden,
        }
    }

    pub(super) fn visible(self) -> bool {
        self != Self::Hidden
    }

    fn headers(self) -> &'static [&'static str] {
        match self {
            Self::Hidden => &[],
            Self::Concentration => &["Time (s)", "[A] (M)"],
            Self::Transforms => &["Time (s)", "[A] (M)", "ln [A]", "1/[A] (1/M)"],
        }
    }

    pub(super) fn height(self, count: usize, font: f64) -> f64 {
        if self.visible() { 12.0 + (count + 1) as f64 * row_height(font) } else { 0.0 }
    }

    pub(super) fn draw(self, doc: &mut Doc, setup: &Setup, samples: &[Pt], width: f64, y: f64, font: f64) {
        if !self.visible() {
            return;
        }
        let headers: Vec<String> = self.headers().iter().map(|label| setup.label(label)).collect();
        let row_height = row_height(font);
        let preferred_width = headers.iter().map(|header| text_w(header, font) + font).fold(9.0 * font, f64::max);
        let cell_width = ((width - 40.0) / headers.len() as f64).min(preferred_width);
        let table_width = cell_width * headers.len() as f64;
        let left = (width - table_width) / 2.0;
        let top = y + 4.0;
        let cell_x = |column| left + (column as f64 + 0.5) * cell_width;
        let cell_y = |row| top + row as f64 * row_height + 1.16 * font;

        doc.rect(left, top, table_width, row_height, "#eeeeee", "none", 0.0);
        for boundary in 0..=samples.len() + 1 {
            let line = top + boundary as f64 * row_height;
            doc.line(left, line, left + table_width, line, "#cccccc", 0.8);
        }
        for (column, header) in headers.iter().enumerate() {
            let header_font = fit_label_font(header, font, cell_width - 0.6 * font);
            doc.raw(&text_el(cell_x(column), cell_y(0), header_font, "middle", "#111111", header, "data-table"));
        }
        for (row, &(time, concentration)) in samples.iter().enumerate() {
            let values = values(time, concentration);
            for (column, &value) in values[..headers.len()].iter().enumerate() {
                doc.raw(&text_el(cell_x(column), cell_y(row + 1), font, "middle", "#111111", &given_fmt(value), "data-table"));
            }
        }
    }
}

fn values(time: f64, concentration: f64) -> [f64; 4] {
    [time, concentration, concentration.ln(), concentration.recip()]
}

/// Like the reference, copy all four quantities even when only a subset is
/// shown. Use plain numeric cells, including an ASCII minus for negative logs.
pub(super) fn spreadsheet(setup: &Setup, samples: &[Pt]) -> String {
    let measurements: Vec<_> = samples.iter().map(|&(time, concentration)| values(time, concentration)).collect();
    let mut text = String::new();
    for (index, header) in DataTable::Transforms.headers().iter().enumerate() {
        if index > 0 { text.push('\n'); }
        text.push_str(&setup.label(header));
        for measurement in &measurements {
            text.push('\t');
            text.push_str(&sig4(measurement[index]).to_string());
        }
    }
    text
}

fn row_height(font: f64) -> f64 {
    1.65 * font
}
