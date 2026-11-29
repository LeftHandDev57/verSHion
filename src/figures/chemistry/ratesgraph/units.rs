use crate::figures::Params;

pub(super) const CONCENTRATIONS: [&str; 3] = ["M", "mol/L", "mol dm⁻³"];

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
        let mut shown = text.replace("1/(M s)", second_order)
            .replace("M/s", rate)
            .replace("1/M", reciprocal)
            .replace("(M)", &format!("({unit})"));
        for delimiter in [' ', ':', '.', ',', ';', ')'] {
            shown = shown.replace(&format!(" M{delimiter}"), &format!(" {unit}{delimiter}"));
        }
        if shown.ends_with(" M") {
            shown.pop();
            shown.push_str(unit);
        }
        shown
    }
}
