//! What stands in for the fonts that come with Windows and Office where they aren't installed.
//!
//! PowerPoint draws a font it doesn't have in Calibri, but it always has these: text in them has to
//! look like them, not like Calibri. A stand-in is the closest open font there is, drawn wider or
//! narrower so that text takes the room it takes in PowerPoint and wraps at the same words.
//!
//! The widths are measurements, not font data: the median width of each letter in the `/Widths`
//! that public PDF files (the NapierOne collection) record for the font, weighted by how often the
//! letter comes in English text.
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use crate::{FontDb, FontFace};

/// A font PowerPoint always has: its average advances in thousandths of an em (regular, bold,
/// italic, bold italic; 0 when not measured), and what stands in for it, closest first. A heavy
/// font is drawn in a heavy style of its stand-in.
struct Known {
    family: &'static str,
    advance: [u16; 4],
    like: &'static [(&'static str, Option<&'static str>)],
}

const fn known(family: &'static str, advance: [u16; 4], like: &'static [(&'static str, Option<&'static str>)]) -> Known {
    Known { family, advance, like }
}

const WIDE: &[(&str, Option<&str>)] =
    &[("DejaVu Sans", None), ("Bitstream Vera Sans", None), ("Noto Sans", None), ("Inter", None), ("Liberation Sans", None)];
const ARIAL: &[(&str, Option<&str>)] = &[("Liberation Sans", None), ("Arial", None), ("Arimo", None), ("Inter", None)];
const NARROW: &[(&str, Option<&str>)] = &[("Liberation Sans Narrow", None), ("Liberation Sans", None), ("Arial", None), ("Inter", None)];
const HEAVY: &[(&str, Option<&str>)] = &[("Inter", Some("Black")), ("Liberation Sans", Some("Bold")), ("Arial", Some("Bold"))];
const ROUNDED: &[(&str, Option<&str>)] = &[("Liberation Sans", Some("Bold")), ("Arial", Some("Bold")), ("Inter", Some("Bold"))];
const HUMANIST: &[(&str, Option<&str>)] = &[("Carlito", None), ("Calibri", None), ("Open Sans", None), ("Inter", None)];
const GEOMETRIC: &[(&str, Option<&str>)] =
    &[("URW Gothic", None), ("TeX Gyre Adventor", None), ("Questrial", None), ("Montserrat", None), ("Inter", None), ("Liberation Sans", None)];
const HAND: &[(&str, Option<&str>)] = &[("Comic Neue", None), ("Comic Relief", None), ("Carlito", None), ("Calibri", None)];
const GEORGIA: &[(&str, Option<&str>)] = &[("Gelasio", None), ("Liberation Serif", None), ("Times New Roman", None), ("Merriweather", None)];
const GARAMOND: &[(&str, Option<&str>)] = &[("EB Garamond", None), ("Liberation Serif", None), ("Times New Roman", None), ("Merriweather", None)];
const PALATINO: &[(&str, Option<&str>)] =
    &[("P052", None), ("TeX Gyre Pagella", None), ("Liberation Serif", None), ("Times New Roman", None), ("Merriweather", None)];
const BOOKMAN: &[(&str, Option<&str>)] =
    &[("URW Bookman", None), ("TeX Gyre Bonum", None), ("Liberation Serif", None), ("Times New Roman", None), ("Merriweather", None)];

const KNOWN: &[Known] = &[
    known("arial black", [550, 550, 550, 550], HEAVY),
    known("arial narrow", [361, 390, 361, 390], NARROW),
    known("arial rounded mt bold", [481, 481, 481, 481], ROUNDED),
    known("arial unicode ms", [440, 476, 440, 476], ARIAL),
    known("book antiqua", [442, 456, 398, 434], PALATINO),
    known("bookman old style", [490, 525, 478, 533], BOOKMAN),
    known("century gothic", [485, 484, 485, 482], GEOMETRIC),
    known("comic sans ms", [467, 496, 0, 0], HAND),
    known("constantia", [433, 472, 420, 0], GEORGIA),
    known("corbel", [408, 0, 394, 0], HUMANIST),
    known("franklin gothic book", [420, 0, 422, 0], ARIAL),
    known("franklin gothic medium", [420, 0, 0, 0], ARIAL),
    known("garamond", [386, 420, 314, 0], GARAMOND),
    known("georgia", [437, 509, 446, 506], GEORGIA),
    known("gill sans", [407, 466, 376, 417], HUMANIST),
    known("gill sans mt", [407, 466, 376, 417], HUMANIST),
    known("impact", [364, 364, 364, 364], HEAVY),
    known("lucida sans unicode", [488, 488, 488, 488], WIDE),
    known("palatino linotype", [442, 456, 0, 0], PALATINO),
    known("segoe ui", [441, 471, 431, 462], ARIAL),
    known("tahoma", [444, 504, 444, 504], ARIAL),
    known("trebuchet ms", [452, 472, 457, 479], ARIAL),
    known("verdana", [508, 566, 508, 566], WIDE),
];

fn of(family: &str) -> Option<&'static Known> {
    KNOWN.iter().find(|k| k.family.eq_ignore_ascii_case(family.trim()))
}

/// How often each character comes in running English text, spaces included.
const TEXT: [(char, u16); 27] = [
    (' ', 230),
    ('e', 127),
    ('t', 91),
    ('a', 82),
    ('o', 75),
    ('i', 70),
    ('n', 67),
    ('s', 63),
    ('h', 61),
    ('r', 60),
    ('d', 43),
    ('l', 40),
    ('c', 28),
    ('u', 28),
    ('m', 24),
    ('w', 24),
    ('f', 22),
    ('g', 20),
    ('y', 20),
    ('p', 19),
    ('b', 15),
    ('v', 10),
    ('k', 8),
    ('j', 2),
    ('x', 2),
    ('q', 1),
    ('z', 1),
];

/// The average advance of running text in `face`, in thousandths of an em. `None` when it lacks
/// some letter.
fn average_advance(face: &FontFace) -> Option<f64> {
    static CACHE: OnceLock<Mutex<HashMap<u32, Option<f64>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(v) = cache.lock().unwrap_or_else(PoisonError::into_inner).get(&face.id()) {
        return *v;
    }
    let (mut sum, mut weights) = (0.0, 0.0);
    for (c, weight) in TEXT {
        sum += f64::from(weight) * face.advance(face.glyph_for(c));
        weights += f64::from(weight);
    }
    let complete = TEXT.iter().all(|(c, _)| face.covers(*c));
    let average = (complete && sum > 0.0 && face.upem > 0.0).then_some(1000.0 * sum / weights / face.upem);
    cache.lock().unwrap_or_else(PoisonError::into_inner).insert(face.id(), average);
    average
}

impl FontDb {
    /// The closest face to `family`, when it is a font PowerPoint always has and one like it is
    /// here.
    pub(crate) fn look_alike(&self, family: &str, style: &str) -> Option<Arc<FontFace>> {
        of(family)?.like.iter().find_map(|(name, heavy)| match heavy {
            Some(heavy) if style.contains("Italic") => self.try_family(name, &format!("{heavy} Italic")),
            Some(heavy) => self.try_family(name, heavy),
            None => self.try_family(name, style),
        })
    }

    /// How much wider to draw `face`, which [`FontDb::document_face`] gave for `family`, so that
    /// text takes the room it takes in `family`. 1 for a font that is here, for one that isn't
    /// known and for a stand-in made to measure.
    pub fn stretch(&self, family: &str, face: &FontFace, bold: bool, italic: bool) -> f64 {
        let Some(known) = of(family).filter(|_| !self.has_family(family)) else { return 1.0 };
        let style = usize::from(bold) + 2 * usize::from(italic);
        // A style that wasn't measured is as wide as the closest one that was.
        let wanted = [style, style & 1, style & 2, 0, 1].iter().find_map(|i| known.advance.get(*i).copied().filter(|a| *a > 0));
        let (Some(wanted), Some(own)) = (wanted, average_advance(face)) else { return 1.0 };
        // Not so far that the letters look like those of another font, nor for a rounding.
        let stretch = (f64::from(wanted) / own).clamp(0.7, 1.25);
        if (stretch - 1.0).abs() < 0.01 { 1.0 } else { stretch }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_in_a_missing_windows_font_takes_its_room() {
        let db = FontDb::global();
        for known in KNOWN.iter().filter(|k| !db.has_family(k.family)) {
            for (i, (bold, style)) in [(false, "Regular"), (true, "Bold")].into_iter().enumerate() {
                let face = db.document_face(known.family, style);
                let Some(own) = average_advance(&face) else { continue };
                let wanted = f64::from(known.advance[i]);
                let stretch = db.stretch(known.family, &face, bold, false);
                if wanted > 0.0 {
                    assert!((own * stretch - wanted).abs() <= (own - wanted).abs(), "{}: {own} × {stretch}, not {wanted}", known.family);
                }
            }
        }
    }

    #[test]
    fn other_fonts_keep_their_width() {
        let db = FontDb::global();
        for family in ["Calibri", "Arial", "No Such Brand Font", ""] {
            assert_eq!(db.stretch(family, &db.document_face(family, "Regular"), false, false), 1.0, "{family}");
        }
    }
}
