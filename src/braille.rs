//! Uncontracted (grade 1) UEB translation and the dot-size presets.

use crate::json::py_str_repr;

/// Dot sizes in mm for one preset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dots {
    pub base: f64,
    pub height: f64,
    pub dot_pitch: f64,
    pub cell_pitch: f64,
    pub line_pitch: f64,
}

/// Preset names in the order the tool lists them.
pub const PRESET_NAMES: [&str; 3] = ["ada-2010", "ukaaf-b008", "nls-800"];

/// Dot sizes of a preset. Sources: 2010 ADA Table 703.3.1 midpoints, UKAAF B008 (2017), NLS Spec 800 (2008).
pub fn preset(name: &str) -> Option<Dots> {
    match name {
        "ada-2010" => Some(Dots { base: 1.55, height: 0.75, dot_pitch: 2.40, cell_pitch: 6.85, line_pitch: 10.10 }),
        "ukaaf-b008" => Some(Dots { base: 1.50, height: 0.50, dot_pitch: 2.50, cell_pitch: 6.00, line_pitch: 10.00 }),
        "nls-800" => Some(Dots { base: 1.44, height: 0.48, dot_pitch: 2.34, cell_pitch: 6.22, line_pitch: 10.16 }),
        _ => None,
    }
}

/// Bit mask of a cell from its dot numbers, for example "145".
fn bits(dots: &str) -> u8 {
    let mut mask: u8 = 0;
    for c in dots.chars() {
        let n = c.to_digit(10).unwrap_or(1);
        mask |= 1u8 << (n - 1);
    }
    mask
}

const A_TO_J: [&str; 10] = ["1", "12", "14", "145", "15", "124", "1245", "125", "24", "245"];
const CAPITAL: &str = "6";
const NUMERIC: &str = "3456";
const GRADE1: &str = "56";

/// Cell of a lowercase ASCII letter.
fn letter(c: char) -> u8 {
    let row1 = "abcdefghij";
    let row2 = "klmnopqrst";
    let row3 = "uvxyz";
    if let Some(i) = row1.find(c) {
        bits(A_TO_J[i])
    } else if let Some(i) = row2.find(c) {
        bits(A_TO_J[i]) | 0x04
    } else if let Some(i) = row3.find(c) {
        bits(A_TO_J[i]) | 0x24
    } else {
        bits("2456") // w
    }
}

fn punct(c: char) -> Option<u8> {
    let dots = match c {
        ',' => "2",
        '.' => "256",
        '?' => "236",
        '!' => "235",
        '-' => "36",
        '\'' => "3",
        ':' => "25",
        ';' => "23",
        _ => return None,
    };
    Some(bits(dots))
}

/// Cells (bit masks, space = 0) for a text, or an error message.
pub fn translate(text: &str) -> Result<Vec<u8>, String> {
    if text.trim().is_empty() {
        return Err("empty text".to_string());
    }
    let chars: Vec<char> = text.chars().collect();
    let mut cells: Vec<u8> = Vec::new();
    let mut numeric = false;
    let mut caps_word = false;
    for (i, &ch) in chars.iter().enumerate() {
        if ch.is_ascii_digit() {
            if !numeric {
                cells.push(bits(NUMERIC));
                numeric = true;
            }
            // Digits 1-9 and 0 use the cells of a-j.
            let idx = "1234567890".find(ch).unwrap_or(0);
            cells.push(letter("abcdefghij".as_bytes()[idx] as char));
            continue;
        }
        let next_is_digit = chars.get(i + 1).map(|c| c.is_ascii_digit()).unwrap_or(false);
        if numeric && (ch == ',' || ch == '.') && next_is_digit {
            cells.push(punct(ch).unwrap_or(0)); // a decimal point or digit comma keeps numeric mode
            continue;
        }
        let after_number = numeric;
        numeric = false;
        if ch == ' ' {
            cells.push(0);
        } else if let Some(p) = punct(ch) {
            cells.push(p);
        } else if ch.is_ascii_alphabetic() {
            if i == 0 || !chars[i - 1].is_ascii_alphabetic() {
                let mut end = i;
                while end < chars.len() && chars[end].is_ascii_alphabetic() {
                    end += 1;
                }
                let run = &chars[i..end];
                caps_word = run.len() >= 2 && run.iter().all(|c| c.is_ascii_uppercase());
                if caps_word {
                    cells.push(bits(CAPITAL));
                    cells.push(bits(CAPITAL));
                }
            }
            if ch.is_ascii_uppercase() && !caps_word {
                cells.push(bits(CAPITAL));
            } else if after_number && ('a'..='j').contains(&ch) {
                cells.push(bits(GRADE1));
            }
            cells.push(letter(ch.to_ascii_lowercase()));
        } else {
            return Err(format!("unsupported character {} at position {}", py_str_repr(&ch.to_string()), i + 1));
        }
    }
    Ok(cells)
}

/// Unicode braille text of the cells.
pub fn to_unicode(cells: &[u8]) -> String {
    cells.iter().map(|&c| char::from_u32(0x2800 + c as u32).unwrap_or(' ')).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ueb(text: &str) -> String {
        to_unicode(&translate(text).unwrap())
    }

    #[test]
    fn room_101() {
        assert_eq!(ueb("Room 101"), "\u{2820}\u{2817}\u{2815}\u{2815}\u{280d}\u{2800}\u{283c}\u{2801}\u{281a}\u{2801}");
    }

    #[test]
    fn caps_word_exit() {
        assert_eq!(ueb("EXIT"), "\u{2820}\u{2820}\u{2811}\u{282d}\u{280a}\u{281e}");
    }

    #[test]
    fn grade1_after_number() {
        assert_eq!(ueb("3a"), "\u{283c}\u{2809}\u{2830}\u{2801}");
    }

    #[test]
    fn title_and_key_lines() {
        assert_eq!(ueb("Demo Center"),
                   "\u{2820}\u{2819}\u{2811}\u{280d}\u{2815}\u{2800}\u{2820}\u{2809}\u{2811}\u{281d}\u{281e}\u{2811}\u{2817}");
        assert_eq!(translate("sc Storage Closet").unwrap().len(), 19);
    }

    #[test]
    fn unsupported_and_empty() {
        assert_eq!(translate("Room @1").unwrap_err(), "unsupported character '@' at position 6");
        assert_eq!(translate("   ").unwrap_err(), "empty text");
        assert!(preset("ada-2010").is_some());
        assert!(preset("other").is_none());
    }
}
