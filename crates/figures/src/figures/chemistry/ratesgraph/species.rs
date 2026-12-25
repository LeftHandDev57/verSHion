use crate::figures::chemistry::data::{sub, subscripts, sup, ELEMENTS};

pub(super) fn display(input: &str) -> String {
    let input = input.trim();
    if input.is_empty() || input == "A" {
        return "A".into();
    }
    let name: String = input.split_whitespace().collect::<Vec<_>>().join(" ")
        .chars().filter(|c| !c.is_control()).collect();
    if name.is_empty() {
        return "A".into();
    }
    formula(&name).unwrap_or_else(|| subscripts(&name))
}

const SUBSCRIPT_DIGITS: &str = "₀₁₂₃₄₅₆₇₈₉";
const SUPERSCRIPT_DIGITS: &str = "⁰¹²³⁴⁵⁶⁷⁸⁹";

fn atom(symbol: &str) -> bool {
    ELEMENTS.iter().any(|entry| entry.0 == symbol)
}

fn formula_symbol(symbol: &str) -> bool {
    // D and T name hydrogen isotopes, and single letters such as A and X
    // also stand for unidentified species in rate-law problems.
    matches!(symbol.as_bytes(), [b'A'..=b'Z']) || atom(symbol)
}

fn charge_suffix(text: &str) -> (&str, &str, Option<char>) {
    let Some((index, sign)) = text.char_indices().last() else { return (text, "", None); };
    let sign = match sign {
        '+' | '⁺' => '⁺',
        '-' | '−' | '⁻' => '⁻',
        _ => return (text, "", None),
    };
    let stem = text[..index].trim_end();
    let prefix = stem.trim_end_matches(|c: char| c.is_ascii_digit() || SUPERSCRIPT_DIGITS.contains(c));
    let magnitude = &stem[prefix.len()..];
    if let Some(body) = prefix.strip_suffix('^').or_else(|| prefix.strip_suffix(' ')) {
        return (body.trim_end(), magnitude, Some(sign));
    }
    if !magnitude.is_empty()
        && (magnitude.chars().all(|c| SUPERSCRIPT_DIGITS.contains(c))
            || atom(prefix)
            || (prefix.starts_with('[') && prefix.ends_with(']')))
    {
        return (prefix, magnitude, Some(sign));
    }
    (stem, "", Some(sign))
}

fn formula(text: &str) -> Option<String> {
    let (body, magnitude, sign) = charge_suffix(text);
    let mut display = String::new();
    for (index, part) in body.split(['·', '.']).enumerate() {
        if index > 0 {
            display.push('·');
        }
        let part = part.trim();
        let remainder = part.trim_start_matches(|c: char| c.is_ascii_digit());
        // A leading multiplier counts the whole component of an adduct.
        display.push_str(&part[..part.len() - remainder.len()]);
        let mut chars = remainder.chars().peekable();
        let mut closers = Vec::new();
        let mut after_atom_or_group = false;
        while let Some(c) = chars.next() {
            match c {
                'A'..='Z' => {
                    let mut symbol = c.to_string();
                    if let Some(lower) = chars.next_if(|c| c.is_ascii_lowercase()) {
                        symbol.push(lower);
                    }
                    if !formula_symbol(&symbol) {
                        return None;
                    }
                    display.push_str(&symbol);
                    after_atom_or_group = true;
                }
                '(' | '[' => {
                    closers.push(if c == '(' { ')' } else { ']' });
                    display.push(c);
                    after_atom_or_group = false;
                }
                ')' | ']' if after_atom_or_group && closers.pop() == Some(c) => display.push(c),
                '0'..='9' if after_atom_or_group => display.push_str(&sub(u32::from(c) - u32::from('0'))),
                _ if after_atom_or_group && SUBSCRIPT_DIGITS.contains(c) => display.push(c),
                _ => return None,
            }
        }
        if !after_atom_or_group || !closers.is_empty() {
            return None;
        }
    }
    if let Some(sign) = sign {
        for c in magnitude.chars() {
            if let Some(digit) = c.to_digit(10) {
                display.push_str(&sup(digit));
            } else {
                display.push(c);
            }
        }
        display.push(sign);
    }
    Some(display)
}
