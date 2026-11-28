//! Infer a single-centre Lewis skeleton, then place its electron domains in 3-D.
use super::{AnglePair, Atom, MOLECULES, Mol, angle_between};
use crate::figures::chemistry::data::{ELEMENTS, atom_info};

#[derive(Clone, Copy)]
struct Element {
    symbol: &'static str,
    valence: i32,
    electronegativity: f64,
    period: i32,
}

fn element(symbol: &str) -> Result<Element, String> {
    let symbol = ELEMENTS
        .iter()
        .map(|e| e.0)
        .find(|&s| s == symbol)
        .ok_or_else(|| format!("Unknown element {symbol}."))?;
    let (valence, electronegativity, period) = match atom_info(symbol) {
        Some(info) => info,
        None => match symbol {
            "K" => (1, 0.82, 4),
            "Ca" => (2, 1.00, 4),
            "Ga" => (3, 1.81, 4),
            "Rb" => (1, 0.82, 5),
            "Sr" => (2, 0.95, 5),
            "In" => (3, 1.78, 5),
            "Sn" => (4, 1.96, 5),
            "Sb" => (5, 2.05, 5),
            "Te" => (6, 2.10, 5),
            _ => {
                return Err(format!(
                    "{symbol} is outside the main-group elements in periods 1–5."
                ));
            }
        },
    };
    Ok(Element {
        symbol,
        valence,
        electronegativity,
        period,
    })
}

fn parse(raw: &str) -> Result<(String, Vec<Element>, i32), String> {
    if raw.chars().count() > 80 {
        return Err("Enter a short formula for a molecule or polyatomic ion.".into());
    }
    let mut normalized = String::new();
    let mut superscript = false;
    for c in raw.chars() {
        if let Some(digit) = "₀₁₂₃₄₅₆₇₈₉".chars().position(|d| d == c) {
            normalized.push(char::from(b'0' + digit as u8));
        } else if let Some(digit) = "⁰¹²³⁴⁵⁶⁷⁸⁹".chars().position(|d| d == c) {
            if !superscript {
                normalized.push('^');
            }
            normalized.push(char::from(b'0' + digit as u8));
            superscript = true;
            continue;
        } else {
            normalized.push(match c {
                '−' | '⁻' => '-',
                '⁺' => '+',
                _ => c,
            });
        }
        superscript = false;
    }
    let mut formula = normalized.trim();
    let mut charge = 0;
    if let Some(sign) = formula.chars().last().filter(|c| matches!(c, '+' | '-')) {
        formula = &formula[..formula.len() - 1];
        let body = formula.trim_end_matches(|c: char| c.is_ascii_digit());
        let digits = &formula[body.len()..];
        let magnitude =
            if !digits.is_empty() && (body.ends_with('^') || body.ends_with(char::is_whitespace)) {
                formula = body;
                digits
                    .parse::<u8>()
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or("Enter a positive charge magnitude before the sign.")?
            } else {
                1
            };
        charge = i32::from(magnitude) * if sign == '+' { 1 } else { -1 };
        formula = formula.trim_end().trim_end_matches('^').trim_end();
    }
    let formula: String = formula.chars().filter(|c| !c.is_whitespace()).collect();
    let body = formula
        .strip_prefix('[')
        .and_then(|f| f.strip_suffix(']'))
        .unwrap_or(&formula);
    let mut rest = body;
    let mut atoms = Vec::new();
    while let Some(first) = rest.bytes().next() {
        if !first.is_ascii_uppercase() {
            return Err("Use element symbols such as N or Cl, followed by their counts.".into());
        }
        let mut end = 1;
        if rest.as_bytes().get(end).is_some_and(u8::is_ascii_lowercase) {
            end += 1;
        }
        let element = element(&rest[..end])?;
        rest = &rest[end..];
        let after_count = rest.trim_start_matches(|c: char| c.is_ascii_digit());
        let digits = &rest[..rest.len() - after_count.len()];
        let count = if digits.is_empty() {
            1
        } else {
            digits
                .parse::<usize>()
                .ok()
                .filter(|&n| n > 0)
                .ok_or("Use a positive, finite count after each element symbol.")?
        };
        if count > 9 - atoms.len() {
            return Err("This formula has too many atoms for a single-centre VSEPR model.".into());
        }
        atoms.extend(std::iter::repeat_n(element, count));
        rest = after_count;
    }
    let mut display = body.to_string();
    if charge != 0 {
        if charge.abs() > 1 {
            display.push_str(&format!(" {}", charge.abs()));
        }
        display.push(if charge > 0 { '+' } else { '-' });
    }
    Ok((display, atoms, charge))
}

fn shell(element: Element) -> i32 {
    if element.period == 1 { 2 } else { 8 }
}

#[derive(Clone, Copy)]
struct Ligand {
    element: Element,
    nonbonding: u8,
}

struct Bonding {
    cost: (i32, i32),
    outer: Vec<Ligand>,
}

/// Try single, double and triple bonds for a plausible skeleton. For a
/// ligand-centred radical, remove one electron from an outer atom that has
/// nonbonding electrons to spare.
fn bonding(centre: Element, outer: &[Element], nonbonding: i32, outer_vacancy: bool) -> Option<Bonding> {
    let shell_size = shell(centre);
    // These centres can be electron-deficient even when they carry a charge
    // or an unpaired electron (for example BF2+ or BF2).
    let min_shell = match centre.symbol {
        "Be" | "B" | "Al" => 0,
        _ => shell_size - nonbonding % 2,
    };
    let max_shell = if centre.period >= 3 { 18 } else { shell_size };
    let mut best = None;
    let mut preferred = None;
    for encoded in 0..3usize.pow(outer.len() as u32) {
        let mut assignment = encoded;
        let mut order_sum = 0;
        let mut charge_sum = 0;
        let mut vacancy = None;
        for (i, &atom) in outer.iter().enumerate() {
            let order = 1 + (assignment % 3) as i32;
            assignment /= 3;
            let outer_shell = shell(atom);
            // Halogens in a polyatomic skeleton normally terminate it with
            // one bond. Allow higher orders when assigning a diatomic bond.
            if 2 * order > outer_shell || (outer.len() > 1 && atom.valence == 7 && order > 1) {
                order_sum = 0;
                break;
            }
            order_sum += order;
            let formal_charge = atom.valence - outer_shell + order;
            charge_sum += formal_charge.abs();
            if outer_vacancy && 2 * order < outer_shell {
                let cost = (formal_charge + 1).abs() - formal_charge.abs();
                if vacancy.is_none_or(|(previous, _)| cost < previous) {
                    vacancy = Some((cost, i));
                }
            }
        }
        let electrons = nonbonding + 2 * order_sum;
        if order_sum > 0 && (min_shell..=max_shell).contains(&electrons) {
            let ligand_cost = match vacancy {
                Some((cost, _)) => cost,
                None if outer_vacancy => continue,
                None => 0,
            };
            let charge = centre.valence - nonbonding - order_sum;
            let cost = (charge_sum + charge.abs() + ligand_cost, (electrons - shell_size).max(0));
            best = Some(best.map_or(cost, |other| cost.min(other)));
            // The displayed Lewis contributor fills the centre's shell with
            // the least expansion first, then minimizes formal charges.
            let preference = (cost.1, cost.0);
            if preferred.is_none_or(|(previous, _, _)| preference < previous) {
                preferred = Some((preference, encoded, vacancy.map(|(_, i)| i)));
            }
        }
    }
    let cost = best?;
    let (_, mut assignment, vacancy) = preferred?;
    let outer = outer.iter().copied().enumerate().map(|(i, element)| {
        let order = 1 + (assignment % 3) as i32;
        assignment /= 3;
        let nonbonding = shell(element) - 2 * order - i32::from(vacancy == Some(i));
        Ligand { element, nonbonding: nonbonding as u8 }
    }).collect();
    Some(Bonding { cost, outer })
}

struct Skeleton {
    centre: Element,
    outer: Vec<Ligand>,
    nonbonding: usize,
}

fn skeleton(atoms: Vec<Element>, charge: i32, display: &str) -> Result<Skeleton, String> {
    if atoms.len() < 2 {
        return Err(
            "A single atom has no molecular shape. Enter a molecule or polyatomic ion.".into(),
        );
    }
    if let Some(metal) = atoms
        .iter()
        .find(|atom| atom.period > 1 && atom.valence <= 2 && atom.symbol != "Be")
    {
        return Err(format!(
            "{} usually forms ionic compounds. Enter a molecule or a polyatomic ion with covalent bonds.",
            metal.symbol
        ));
    }
    let count = |symbol| atoms.iter().filter(|atom| atom.symbol == symbol).count();
    if atoms.len() == 3 && charge == 0 && count("H") == 1 && count("O") == 1 && count("Cl") == 1 {
        return Err(format!("The single-centre model does not cover {display}."));
    }
    // Peroxides, disulfane and diazene have a two-centre backbone.
    let two_hydrogens_on_two_centres = atoms.len() == 4
        && count("H") == 2
        && ["N", "O", "S"].iter().any(|&symbol| count(symbol) == 2);
    // Nitrous acid has an O–H bond alongside its nitrogen centre.
    let nitrous_acid = charge == 0 && count("H") == 1 && count("N") == 1 && count("O") == 2
        && atoms.len() == 4;
    if (atoms.len() > 2 && count("C") > 1)
        || (atoms.len() == 3 && count("N") == 2 && count("O") == 1)
        || (count("C") == 1 && count("H") >= 4 && count("O") > 0)
        || two_hydrogens_on_two_centres
        || nitrous_acid
    {
        return Err(format!(
            "{display} needs more than one centre for its bonding skeleton."
        ));
    }

    let total: i32 = atoms.iter().map(|a| a.valence).sum::<i32>() - charge;
    let outer_shells: i32 = atoms.iter().copied().map(shell).sum();
    // In AXn, the atom that occurs once is the centre, independent of
    // the order in which the two symbols were typed.
    let two_elements_one_centre =
        atoms.len() > 2 && atoms.iter().any(|a| count(a.symbol) == atoms.len() - 1);
    let mut best: Option<((i32, bool, u64, i32), Skeleton)> = None;
    for (i, &centre) in atoms.iter().enumerate() {
        if centre.symbol == "H" && atoms.iter().any(|a| a.symbol != "H") {
            continue;
        }
        if atoms[..i].iter().any(|a| a.symbol == centre.symbol) {
            continue;
        }
        let repeated = count(centre.symbol) > 1;
        if two_elements_one_centre && repeated {
            continue;
        }
        let remaining = total - outer_shells + shell(centre);
        if remaining < -1 {
            continue;
        }
        let nonbonding = remaining.max(0);
        let outer: Vec<_> = atoms
            .iter()
            .enumerate()
            .filter(|&(j, _)| j != i)
            .map(|(_, &a)| a)
            .collect();
        let Some(Bonding { cost: (formal, expansion), outer }) = bonding(centre, &outer, nonbonding, remaining == -1) else {
            continue;
        };
        let score = (formal, repeated, centre.electronegativity.to_bits(), expansion);
        if best.as_ref().is_none_or(|(previous, _)| score < *previous) {
            best = Some((
                score,
                Skeleton {
                    centre,
                    outer,
                    nonbonding: nonbonding as usize,
                },
            ));
        }
    }
    best.map(|(_, candidate)| candidate).ok_or_else(|| {
        format!("No single-centre bonding skeleton could be inferred for {display}.")
    })
}

struct Layout {
    shape: &'static str,
    template: &'static Mol<'static>,
    /// Template atom indices. Bonding domains come first.
    order: &'static [usize],
    open: (f64, f64),
}

fn layout(bonds: usize, nonbonding: usize) -> Option<Layout> {
    let (shape, preset, order, open): (_, _, &[_], _) = match (bonds, nonbonding) {
        (1, 0) => ("Linear", 0, &[1], (0.0, 0.0)),
        (1, 1) => ("Linear", 0, &[1, 2], (0.0, 0.0)),
        (1, 2) => ("Linear", 1, &[1, 2, 3], (0.0, 0.0)),
        (1, 3) => ("Linear", 2, &[1, 2, 3, 4], (202.0, 21.0)),
        (2, 0) => ("Linear", 0, &[1, 2], (0.0, 0.0)),
        (2, 1) => ("Bent", 1, &[1, 2, 3], (0.0, 0.0)),
        (2, 2) => ("Bent", 2, &[1, 2, 3, 4], (202.0, 21.0)),
        (2, 3) => ("Linear", 5, &[4, 5, 1, 2, 3], (45.0, 20.0)),
        (3, 0) => ("Trigonal planar", 1, &[1, 2, 3], (0.0, 0.0)),
        (3, 1) => ("Trigonal pyramidal", 2, &[1, 2, 3, 4], (202.0, 21.0)),
        (3, 2) => ("T-shaped", 5, &[1, 4, 5, 2, 3], (45.0, 0.0)),
        (4, 0) => ("Tetrahedral", 2, &[1, 2, 3, 4], (202.0, 21.0)),
        (4, 1) => ("See-saw", 5, &[2, 3, 4, 5, 1], (250.0, 0.0)),
        (4, 2) => ("Square planar", 6, &[1, 2, 3, 4, 5, 6], (0.0, 0.0)),
        (5, 0) => ("Trigonal bipyramidal", 5, &[1, 2, 3, 4, 5], (250.0, 0.0)),
        (5, 1) => ("Square pyramidal", 6, &[1, 2, 3, 4, 5, 6], (15.0, 20.0)),
        (6, 0) => ("Octahedral", 6, &[1, 2, 3, 4, 5, 6], (0.0, 20.0)),
        _ => return None,
    };
    Some(Layout {
        shape,
        template: &MOLECULES[preset],
        order,
        open,
    })
}

fn order_ligands(layout: &Layout, outer: &mut [Ligand]) {
    match (layout.order.len(), outer.len()) {
        // The axial bonds follow the equatorial ones in these templates.
        (5, 3..=5) => outer.sort_by(|a, b| {
            let (a, b) = (a.element, b.element);
            a.electronegativity.total_cmp(&b.electronegativity).then(a.symbol.cmp(b.symbol))
        }),
        // The least common ligand goes at the apex, opposite the lone pair.
        (6, 5) => {
            let apex = (0..outer.len()).min_by_key(|&i| {
                let symbol = outer[i].element.symbol;
                (outer.iter().filter(|a| a.element.symbol == symbol).count(), symbol)
            }).expect("five ligands");
            outer.swap(apex, 4);
        }
        _ => {}
    }
}

fn angles(atoms: &[Atom]) -> Vec<AnglePair> {
    let mut pairs: Vec<AnglePair> = Vec::new();
    for a in 1..atoms.len() {
        for b in a + 1..atoms.len() {
            let angle = angle_between(atoms[a].pos, atoms[b].pos);
            let (angle, text) = if angle < 100.0 {
                (90.0, "90°")
            } else if angle < 115.0 {
                (109.5, "109.5°")
            } else if angle < 150.0 {
                (120.0, "120°")
            } else {
                (180.0, "180°")
            };
            if !pairs.iter().any(|p| p.angle == angle) {
                pairs.push(AnglePair { a, b, angle, text });
            }
        }
    }
    if pairs.len() > 1 {
        pairs.retain(|pair| pair.angle < 180.0);
    }
    pairs.sort_by(|a, b| b.angle.total_cmp(&a.angle));
    pairs
}

pub(super) struct Model {
    display: String,
    ax: String,
    layout: Layout,
    atoms: Vec<Atom>,
    lone: Vec<[f64; 3]>,
    pairs: Vec<AnglePair>,
    pub radical: Option<[f64; 3]>,
    pub charge: i32,
    pub outer_electrons: Vec<u8>,
}

impl Model {
    pub fn molecule(&self) -> Mol<'_> {
        Mol {
            name: &self.display,
            display: &self.display,
            ax: &self.ax,
            domains: self.layout.order.len(),
            domain_geo: self.layout.template.domain_geo,
            shape: self.layout.shape,
            open: self.layout.open,
            atoms: &self.atoms,
            lone: &self.lone,
            pairs: &self.pairs,
            why: "Each bonded atom contributes one domain. Nonbonding domains affect the orientation of those bonds.",
            why_plain: "Each bonded atom contributes one domain. Nonbonding domains affect the orientation of those bonds.",
        }
    }
}

pub(super) fn model(raw: &str) -> Result<Model, String> {
    let (display, atoms, charge) = parse(raw)?;
    let Skeleton {
        centre,
        mut outer,
        nonbonding,
    } = skeleton(atoms, charge, &display)?;
    let bonds = outer.len();
    let lone = nonbonding / 2;
    let unpaired = nonbonding % 2 == 1;
    // For a period-two centre with three bonds and no lone pairs, the
    // unpaired p electron leaves the bonds in a plane. Include it in AXE
    // notation without adding a fourth direction to the geometry.
    let planar_radical = unpaired && centre.period == 2 && bonds == 3 && lone == 0;
    let nonbonding_domains = lone + usize::from(unpaired);
    let mut ax = if bonds == 1 {
        "AX".into()
    } else {
        format!("AX{bonds}")
    };
    if nonbonding_domains > 0 {
        ax.push('E');
        if nonbonding_domains > 1 {
            ax.push_str(&nonbonding_domains.to_string());
        }
    }
    let layout = layout(bonds, nonbonding_domains - usize::from(planar_radical)).ok_or_else(|| {
        format!(
            "The {} centre in {display} has an unsupported {ax} arrangement.",
            centre.symbol
        )
    })?;
    order_ligands(&layout, &mut outer);
    let dirs = layout.order.iter().map(|&i| layout.template.atoms[i].pos);
    let mut atoms = vec![Atom {
        sym: centre.symbol,
        pos: [0.0; 3],
        central: true,
    }];
    atoms.extend(outer.iter().zip(dirs.clone()).map(|(a, pos)| Atom {
        sym: a.element.symbol,
        pos,
        central: false,
    }));
    let lone = dirs.skip(bonds).take(lone).collect();
    let pairs = angles(&atoms);
    let radical = unpaired.then(|| {
        if planar_radical {
            [0.0, 0.0, 1.0]
        } else {
            let index = layout.order[layout.order.len() - 1];
            layout.template.atoms[index].pos
        }
    });
    Ok(Model {
        display,
        ax,
        layout,
        atoms,
        lone,
        pairs,
        radical,
        charge,
        outer_electrons: outer.iter().map(|a| a.nonbonding).collect(),
    })
}

pub(super) fn single_bond_electrons(symbol: &str) -> u8 {
    element(symbol).map_or(0, |atom| (shell(atom) - 2) as u8)
}
