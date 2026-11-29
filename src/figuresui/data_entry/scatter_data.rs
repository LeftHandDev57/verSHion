//! The scatterplot's x/y table edits the same pairs as the multiline editor.
use egui::{Id, TextEdit, Ui};

use crate::figures::data;
use crate::figures::stats::scatter;

#[derive(Clone, Default)]
struct Table {
    /// Last value read from or written to the figure. Undo, Examples and CSV can replace it.
    source: String,
    rows: Vec<[String; 2]>,
    incomplete: bool,
}

fn cell_number(text: &str) -> Option<f64> {
    text.trim()
        .replace('\u{2212}', "-")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && v.abs() <= data::MAX_ABS)
}

pub(super) fn table_selected(ui: &mut Ui, id: Id) -> bool {
    let mode = id.with("table_selected");
    let mut selected = ui.data(|d| d.get_temp(mode)).unwrap_or(false);
    let previous = selected;
    ui.horizontal(|ui| {
        ui.selectable_value(&mut selected, false, "Pairs list");
        ui.selectable_value(&mut selected, true, "Edit as table");
    });
    if selected != previous {
        reset(ui, id);
        ui.data_mut(|d| d.insert_temp(mode, selected));
    }
    selected
}

pub(super) fn reset(ui: &Ui, id: Id) {
    ui.data_mut(|d| d.remove::<Table>(id.with("table")));
}

pub(super) fn edit(ui: &mut Ui, id: Id, text: &str) -> (Option<String>, bool) {
    let state_id = id.with("table");
    let mut table: Table = ui.data_mut(|d| d.remove_temp(state_id)).unwrap_or_default();
    if table.source != text {
        table.source = text.to_owned();
        // f64's shortest representation round-trips, including small values from existing data.
        table.rows = data::pairs(&scatter::point_rows(text))
            .into_iter()
            .map(|(x, y)| [x.to_string(), y.to_string()])
            .collect();
        table.incomplete = false;
    }
    if table.rows.len() < data::MAX_ROWS
        && table
            .rows
            .last()
            .is_none_or(|row| row.iter().all(|cell| cell_number(cell).is_some()))
    {
        table.rows.push(Default::default());
    }
    let spacing = ui.spacing();
    let width =
        (ui.available_width() - spacing.item_spacing.x - spacing.scroll.allocated_width()) / 2.0;
    ui.horizontal(|ui| {
        for axis in ["x", "y"] {
            ui.add_sized([width, 16.0], egui::Label::new(axis));
        }
    });
    let height = ui.spacing().interact_size.y;
    let mut changed = false;
    egui::ScrollArea::vertical()
        .id_salt(id.with("table_scroll"))
        .max_height(130.0)
        .show_rows(ui, height, table.rows.len(), |ui, visible| {
            for index in visible {
                ui.horizontal(|ui| {
                    for (column, axis) in ["x", "y"].into_iter().enumerate() {
                        let input = TextEdit::singleline(&mut table.rows[index][column])
                            .id(id.with(("cell", index, column)))
                            .clip_text(true);
                        let response = ui
                            .add_sized([width, height], input)
                            .accessible_name(format!("{axis}, point {}", index + 1));
                        changed |= response.changed();
                    }
                });
            }
        });
    let updated = changed.then(|| {
        table.incomplete = false;
        let mut complete = Vec::new();
        for [x, y] in &table.rows {
            if let (Some(x), Some(y)) = (cell_number(x), cell_number(y)) {
                complete.push(format!("{x}, {y}"));
            } else {
                table.incomplete |= !x.trim().is_empty() || !y.trim().is_empty();
            }
        }
        complete.join("\n")
    });
    if let Some(ref value) = updated {
        table.source = value.clone();
    }
    let incomplete = table.incomplete;
    if incomplete {
        ui.label(crate::theme::muted(
            "Enter both coordinates to plot a point.",
        ));
    }
    ui.data_mut(|d| d.insert_temp(state_id, table));
    (updated, incomplete)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::figures::{ParamDef, Params};
    use egui_kittest::kittest::Queryable;

    #[test]
    fn scatterplot_table_cells_define_the_plotted_point() {
        let def = ParamDef::data("pts", "Pairs", 2, "");
        let p = Params::defaults(std::slice::from_ref(&def));
        let mut h = crate::figuresui::ui_test::harness(
            move |ui, p| super::super::data_control(ui, "scatterplot", &def, 2, "Pairs", p),
            p,
        );
        h.run();
        h.get_by_label("Edit as table").click();
        h.run();
        h.get_by_label("x, point 1").focus();
        h.run();
        h.get_by_label("x, point 1").type_text("3");
        h.run();
        assert!(data::pairs(h.state().s("pts")).is_empty());
        h.get_by_label("y, point 1").focus();
        h.run();
        h.get_by_label("y, point 1").type_text("7");
        h.run();
        assert_eq!(data::pairs(h.state().s("pts")), vec![(3.0, 7.0)]);
        assert!(h.query_by_label("x, point 2").is_some());
        h.get_by_label("Pairs list").click();
        h.run();
        assert_eq!(h.state().s("pts"), "3, 7");
    }
}
