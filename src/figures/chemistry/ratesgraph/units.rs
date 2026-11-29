use crate::figures::Params;

pub(super) const CONCENTRATIONS: [&str; 3] = ["M", "mol/L", "mol dm⁻³"];
pub(super) const TIMES: [&str; 3] = ["Seconds", "Minutes", "Hours"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ConcentrationUnit {
    Molar,
    Litres,
    CubicDecimetres,
}

impl ConcentrationUnit {
    pub(super) fn read(p: &Params) -> Self {
        match p.s("concentration_unit") {
            "mol/L" => Self::Litres,
            "mol dm⁻³" => Self::CubicDecimetres,
            _ => Self::Molar,
        }
    }

    /// Format the unit tokens in the figure's working, axes, and control labels.
    /// All three concentration units have the same numerical magnitude.
    pub(super) fn format(self, text: &str) -> String {
        let (unit, reciprocal, rate, second_order) = match self {
            Self::Molar => return text.to_owned(),
            Self::Litres => ("mol/L", "L/mol", "mol L⁻¹ s⁻¹", "L mol⁻¹ s⁻¹"),
            Self::CubicDecimetres => ("mol dm⁻³", "dm³ mol⁻¹", "mol dm⁻³ s⁻¹", "dm³ mol⁻¹ s⁻¹"),
        };
        let shown = text.replace("1/(M s)", second_order)
            .replace("M/s", rate)
            .replace("1/M", reciprocal);
        unit_token(shown, "M", unit)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TimeUnit {
    Seconds,
    Minutes,
    Hours,
}

impl TimeUnit {
    pub(super) fn read(p: &Params) -> Self {
        match p.s("time_unit") {
            "Minutes" => Self::Minutes,
            "Hours" => Self::Hours,
            _ => Self::Seconds,
        }
    }

    pub(super) fn format(self, text: &str) -> String {
        let unit = match self {
            Self::Seconds => return text.to_owned(),
            Self::Minutes => "min",
            Self::Hours => "h",
        };
        let inverse = format!("{unit}⁻¹");
        let shown = text.replace("s⁻¹", &inverse)
            .replace("1/s", &inverse)
            .replace("M/s", &format!("M/{unit}"));
        unit_token(shown, "s", unit)
    }
}

fn unit_token(mut text: String, from: &str, to: &str) -> String {
    text = text.replace(&format!("({from})"), &format!("({to})"));
    for delimiter in [' ', ':', '.', ',', ';', ')'] {
        text = text.replace(&format!(" {from}{delimiter}"), &format!(" {to}{delimiter}"));
    }
    if text.ends_with(&format!(" {from}")) {
        text.truncate(text.len() - from.len());
        text.push_str(to);
    }
    text
}
