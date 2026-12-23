// Which of the installed fonts a `font-family` list and a `font-weight` lead
// to (docs/font-family.md step 4). cosmic-text takes one family, by its exact
// name, and only at a weight the family has: with another it falls back to
// any font of that weight. So the choice is made here, as CSS makes it, and
// cosmic-text gets a name and a weight that are there.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use cosmic_text::{
    Attrs, Fallback, FamilyOwned, FontSystem, PlatformFallback,
    fontdb::{ID, Stretch, Style, Weight},
};
use mb_style::css::FontFaceStyle;

use crate::font_system::{PageFont, hold, machine_names};

/// A `font-family` list as text carries it (`TextCommand::font_family`): the
/// names in order, in lower case, one a line.
pub(crate) fn family_list<'a>(names: impl IntoIterator<Item = &'a String>) -> String {
    let names: Vec<String> = names.into_iter().map(|name| name.to_lowercase()).collect();
    names.join("\n")
}

/// What cosmic-text is asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Font {
    family: FamilyOwned,
    weight: u16,
}

impl Font {
    pub(crate) fn attrs(&self) -> Attrs<'_> {
        Attrs::new()
            .family(self.family.as_family())
            .weight(Weight(self.weight))
    }
}

/// The names of the installed page's fonts, and the answers so far. Changes
/// with the FontSystem, while that is held.
static INSTALLED: LazyLock<Mutex<Names>> = LazyLock::new(Mutex::default);

#[derive(Default)]
struct Names {
    /// By name in lower case, in the order of the rules.
    page: HashMap<String, Vec<PageFace>>,
    found: HashMap<(String, u16), Font>,
}

/// Far more than a page has; a script can make up names without end.
const MAX_FOUND: usize = 1024;

struct PageFace {
    id: ID,
    /// The name it has in the database.
    label: String,
    weight: (u16, u16),
    upright: bool,
}

/// `faces`: the page fonts that went into the FontSystem, their ids and names
/// there.
pub(crate) fn install<'a>(faces: impl Iterator<Item = (&'a PageFont, ID, String)>) {
    let mut page: HashMap<String, Vec<PageFace>> = HashMap::new();
    for (font, id, label) in faces {
        let face = PageFace {
            id,
            label,
            weight: font.face.weight,
            upright: font.face.style == FontFaceStyle::Normal,
        };
        let name = font.face.family.to_lowercase();
        page.entry(name).or_default().push(face);
    }
    *hold(&INSTALLED) = Names {
        page,
        found: HashMap::new(),
    };
}

/// The font for text of `list` ([`family_list`]) at `weight`.
pub(crate) fn find(fonts: &FontSystem, list: Option<&str>, weight: u16) -> Font {
    let list = list.unwrap_or_default();
    let mut names = hold(&INSTALLED);
    let key = (list.to_string(), weight);
    if let Some(font) = names.found.get(&key) {
        return font.clone();
    }
    let font = first_there(fonts, &names, list, weight);
    if names.found.len() >= MAX_FOUND {
        names.found.clear();
    }
    names.found.insert(key, font.clone());
    font
}

fn first_there(fonts: &FontSystem, names: &Names, list: &str, weight: u16) -> Font {
    for name in list.split('\n') {
        // A page's own name comes before the machine's.
        if let Some(faces) = names.page.get(name) {
            return page_font(fonts, faces, weight);
        }
        match name {
            "monospace" | "ui-monospace" => return monospace(weight),
            "serif" | "ui-serif" => {
                let serif = SERIF
                    .iter()
                    .find(|name| machine_names().contains_key(**name));
                return match serif {
                    Some(serif) => machine_font(fonts, serif, weight),
                    None => default_font(fonts, weight),
                };
            }
            "sans-serif" | "system-ui" | "ui-sans-serif" | "ui-rounded" | "cursive" | "fantasy"
            | "math" | "emoji" | "fangsong" => return default_font(fonts, weight),
            // Two more names of `system-ui`, on a Mac only.
            "-apple-system" | "blinkmacsystemfont" if cfg!(target_os = "macos") => {
                return default_font(fonts, weight);
            }
            _ if machine_names().contains_key(name) => return machine_font(fonts, name, weight),
            _ => {}
        }
    }
    // None of them is here. Code still lines up.
    let mono = |name: &str| {
        name.contains("mono")
            || name.contains("courier")
            || matches!(name, "menlo" | "consolas" | "monaco")
    };
    if list.split('\n').any(mono) {
        monospace(weight)
    } else {
        default_font(fonts, weight)
    }
}

/// `serif`: the first the machine has (Chrome's on a Mac is Times).
const SERIF: &[&str] = &["times", "dejavu serif", "liberation serif", "freeserif"];

/// cosmic-text picks a monospace font itself, at any weight.
fn monospace(weight: u16) -> Font {
    Font {
        family: FamilyOwned::Monospace,
        weight,
    }
}

/// The page's face for `weight`. Of two rules that are as good the later one
/// counts.
fn page_font(fonts: &FontSystem, faces: &[PageFace], weight: u16) -> Font {
    // Text is never asked for in italics here (`font-style` isn't shaped).
    let best = faces
        .iter()
        .rev()
        .min_by_key(|face| (!face.upright, distance(weight, face.weight)))
        .expect("a name has a face");
    let own = fonts.db().face(best.id).map_or(400, |face| face.weight.0);
    let (lightest, heaviest) = best.weight;
    let within = weight.clamp(lightest, heaviest);
    Font {
        family: FamilyOwned::Name(best.label.as_str().into()),
        weight: if has_weight(fonts, best.id, within) {
            within
        } else {
            own
        },
    }
}

/// The font `name` of the machine at the weight it has that is best for
/// `weight`.
fn machine_font(fonts: &FontSystem, name: &str, weight: u16) -> Font {
    let (exact, ids) = &machine_names()[name];
    Font {
        family: FamilyOwned::Name(exact.as_str().into()),
        weight: nearest_weight(fonts, ids, weight),
    }
}

/// cosmic-text's default font. It has no name of its own: "Open Sans", or
/// the first of the fallback fonts that has the character, and only at a
/// weight they have.
fn default_font(fonts: &FontSystem, weight: u16) -> Font {
    let first = ["Open Sans"]
        .iter()
        .chain(PlatformFallback.common_fallback())
        .find_map(|name| machine_names().get(&name.to_lowercase()));
    Font {
        family: FamilyOwned::SansSerif,
        weight: first.map_or(weight, |(_, ids)| nearest_weight(fonts, ids, weight)),
    }
}

fn nearest_weight(fonts: &FontSystem, ids: &[ID], weight: u16) -> u16 {
    let plain = |fonts: &FontSystem, id: ID| {
        let face = fonts.db().face(id);
        face.map(|f| {
            (
                f.weight.0,
                f.style == Style::Normal && f.stretch == Stretch::Normal,
            )
        })
    };
    let faces: Vec<(ID, u16, bool)> = ids
        .iter()
        .filter_map(|&id| plain(fonts, id).map(|(own, plain)| (id, own, plain)))
        .collect();
    // A family of condensed or italic faces only is taken as it is.
    let some_plain = faces.iter().any(|(_, _, plain)| *plain);
    let faces = faces.iter().filter(|(_, _, plain)| *plain == some_plain);
    if faces.clone().any(|(_, own, _)| *own == weight)
        || faces
            .clone()
            .any(|(id, _, _)| has_weight(fonts, *id, weight))
    {
        return weight;
    }
    faces
        .map(|(_, own, _)| *own)
        .min_by_key(|own| distance(weight, (*own, *own)))
        .unwrap_or(weight)
}

/// Whether a variable font can be `weight`. Read from the file, not through
/// `FontSystem::get_font`, which takes 50 ms for a big CJK font.
fn has_weight(fonts: &FontSystem, id: ID, weight: u16) -> bool {
    let axis = fonts.db().with_face_data(id, weight_axis).flatten();
    axis.is_some_and(|(min, max)| (min..=max).contains(&f32::from(weight)))
}

/// The ends of the `wght` axis of the `index`th font in `file` (OpenType
/// `fvar`).
fn weight_axis(file: &[u8], index: u32) -> Option<(f32, f32)> {
    let u32_at = |at: usize| Some(u32::from_be_bytes(*file.get(at..)?.first_chunk()?));
    let u16_at = |at: usize| Some(u16::from_be_bytes(*file.get(at..)?.first_chunk()?) as usize);
    let font = match file.get(..4)? {
        b"ttcf" => u32_at(12 + 4 * index as usize)? as usize,
        _ => 0,
    };
    let fvar = (0..u16_at(font + 4)?)
        .map(|table| font + 12 + 16 * table)
        .find(|&at| file.get(at..at + 4) == Some(b"fvar"))?;
    let fvar = u32_at(fvar + 8)? as usize;
    let (axes, count, size) = (u16_at(fvar + 4)?, u16_at(fvar + 8)?, u16_at(fvar + 10)?);
    let axis = (0..count)
        .map(|axis| fvar + axes + size * axis)
        .find(|&at| file.get(at..at + 4) == Some(b"wght"))?;
    let fixed = |at: usize| Some(u32_at(at)? as i32 as f32 / 65536.0);
    Some((fixed(axis + 4)?, fixed(axis + 12)?))
}

/// How far `weight` is from a face that is for the weights `lightest` to
/// `heaviest`, less is better (CSS Fonts 4 §5.2): 400 to 500 looks up to 500
/// first, then lighter, then heavier; lighter text looks lighter first and
/// heavier text heavier.
fn distance(weight: u16, (lightest, heaviest): (u16, u16)) -> (u8, u16) {
    let (heavier, by) = if weight < lightest {
        (true, lightest - weight)
    } else {
        (false, weight.saturating_sub(heaviest))
    };
    let later = match weight {
        _ if by == 0 => 0,
        400..=500 if heavier => 1 + 2 * u8::from(lightest > 500),
        400..=500 => 2,
        ..400 => 1 + u8::from(heavier),
        _ => 1 + u8::from(!heavier),
    };
    (later, by)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_name_that_is_there_counts() {
        let fonts = crate::font_system::machine_font_system();
        let family = |list: &str| find(&fonts, Some(list), 400).family;
        let default = FamilyOwned::SansSerif;
        assert_eq!(family(""), default);
        assert_eq!(family("no such font"), default);
        assert_eq!(family("no such font\nmonospace"), FamilyOwned::Monospace);
        assert_eq!(family("sans-serif\nmonospace"), default);
        // None is here, but one says what it would look like.
        assert_eq!(family("no such font\nno such mono"), FamilyOwned::Monospace);
        for (name, (exact, _)) in machine_names() {
            let named = FamilyOwned::Name(exact.as_str().into());
            assert_eq!(family(&format!("no such font\n{name}\nmonospace")), named);
        }
    }

    #[test]
    fn a_variable_font_says_which_weights_it_can_be() {
        // A file of one table with two axes: 14 to 32 (opsz), 100 to 900.
        let fixed = |value: i32| (value << 16).to_be_bytes();
        let mut file = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        file.extend(*b"fvar");
        file.extend([0_u32, 28, 56].iter().flat_map(|n| n.to_be_bytes()));
        file.extend(
            [1, 0, 16, 2, 2, 20, 0, 0]
                .iter()
                .flat_map(|n: &u16| n.to_be_bytes()),
        );
        for (tag, min, max) in [(*b"opsz", 14, 32), (*b"wght", 100, 900)] {
            file.extend(tag);
            file.extend([fixed(min), fixed(min), fixed(max), [0; 4]].concat());
        }
        assert_eq!(weight_axis(&file, 0), Some((100.0, 900.0)));
        for end in 0..file.len() - 8 {
            assert_eq!(weight_axis(&file[..end], 0), None);
        }
    }

    #[test]
    fn a_weight_is_one_the_font_has() {
        let fonts = crate::font_system::machine_font_system();
        for (name, (_, ids)) in machine_names() {
            for weight in [100, 350, 400, 500, 700, 1000] {
                let found = find(&fonts, Some(name), weight).weight;
                assert!(
                    ids.iter().any(|&id| {
                        let own = fonts.db().face(id).unwrap().weight.0;
                        own == found || has_weight(&fonts, id, found)
                    }),
                    "{name} {weight} -> {found}"
                );
            }
        }
    }

    #[test]
    fn a_missing_weight_goes_where_css_says() {
        let pick = |weight: u16, faces: &[u16]| {
            *faces
                .iter()
                .min_by_key(|own| distance(weight, (**own, **own)))
                .unwrap()
        };
        assert_eq!(pick(400, &[300, 500, 700]), 500);
        assert_eq!(pick(450, &[400, 600]), 400);
        assert_eq!(pick(500, &[400, 600]), 400);
        assert_eq!(pick(400, &[600, 900]), 600);
        assert_eq!(pick(350, &[100, 400]), 100);
        assert_eq!(pick(300, &[400, 700]), 400);
        assert_eq!(pick(600, &[400, 900]), 900);
        assert_eq!(pick(900, &[300, 400]), 400);
        // A range has every weight in it.
        assert_eq!(distance(350, (100, 900)), (0, 0));
    }
}
