// Which of the installed fonts a `font-family` list and a `font-weight` lead
// to (docs/font-family.md step 4). cosmic-text takes one family, by its exact
// name, and only at a weight the family has: with another it falls back to
// any font of that weight. So the choice is made here, as CSS makes it, and
// cosmic-text gets a name and a weight that are there.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use cosmic_text::{
    Attrs, Fallback, FamilyOwned, FontSystem, PlatformFallback,
    fontdb::{FaceInfo, ID, Stretch, Style, Weight},
};
use mb_style::css::{FontFaceStyle, properties::GENERIC_FAMILIES};

use crate::font_system::{PageFont, family_with_bold, hold, machine_names};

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
    /// The machine's family that has its bold ([`family_with_bold`]).
    bold: Option<String>,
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
            bold: family_with_bold(font),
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

/// The browser's own text (`palette::MONO`, or no name) comes here too, so no
/// name of a page may stand in for a generic one or for none: with a font of
/// its own there, a page could write another address in the address bar. A
/// page's `@font-face` for `"monospace"`, quotes and all, is not found.
fn first_there(fonts: &FontSystem, names: &Names, list: &str, weight: u16) -> Font {
    let machine = |names: &[&'static str]| {
        let name = names
            .iter()
            .find(|name| machine_names().contains_key(**name));
        name.map(|name| machine_font(fonts, name, weight))
    };
    let default = || default_font(fonts, weight);
    // cosmic-text looks for a monospace font among the page's fonts too.
    let monospace = || {
        machine(MONOSPACE).unwrap_or(Font {
            family: FamilyOwned::Monospace,
            weight,
        })
    };
    for name in list.split('\n').filter(|name| !name.is_empty()) {
        match name {
            "monospace" => return monospace(),
            "serif" => return machine(SERIF).unwrap_or_else(default),
            _ if GENERIC_FAMILIES.contains(&name) => return default(),
            _ => {}
        }
        // A page's own name comes before the machine's.
        if let Some(faces) = names.page.get(name) {
            return page_font(fonts, faces, weight);
        }
        if machine_names().contains_key(name) {
            return machine_font(fonts, name, weight);
        }
        // Two more names of `system-ui`, on a Mac only.
        if cfg!(target_os = "macos") && matches!(name, "-apple-system" | "blinkmacsystemfont") {
            return default();
        }
    }
    // None of them is here. Code still lines up.
    let mono = |name: &str| {
        name.contains("mono")
            || name.contains("courier")
            || matches!(name, "menlo" | "consolas" | "monaco")
    };
    if list.split('\n').any(mono) {
        monospace()
    } else {
        default()
    }
}

/// `serif`: the first the machine has (Chrome's on a Mac is Times).
const SERIF: &[&str] = &["times", "dejavu serif", "liberation serif", "freeserif"];

/// `monospace`: the same (Chrome's on a Mac is Menlo).
const MONOSPACE: &[&str] = &[
    "menlo",
    "noto sans mono",
    "dejavu sans mono",
    "liberation mono",
    "freemono",
];

/// The weights a page's font of one weight (not a variable one) is in the
/// database at besides its own (`font_system`). cosmic-text looks for the characters it lacks at the
/// weight it was asked for, and few fonts have a 300 or a 900: digits came out
/// of the emoji font.
pub(crate) const PAGE_WEIGHTS: [u16; 2] = [400, 700];

/// From here on text is bold, and a lighter font is made bold for it (CSS
/// Fonts 4 §2.5).
pub(crate) const BOLD: u16 = 600;

/// The page's face for `weight`. Of two rules that are as good the later one
/// counts.
fn page_font(fonts: &FontSystem, faces: &[PageFace], weight: u16) -> Font {
    // Text is never asked for in italics here (`font-style` isn't shaped).
    let best = faces
        .iter()
        .rev()
        .min_by_key(|face| (!face.upright, distance(weight, face.weight)))
        .expect("a name has a face");
    // A browser makes a bold of a font that has none. This one doesn't, but
    // the machine may have the real one: `local("Arial")` is the regular.
    if weight >= BOLD
        && best.weight.1 < BOLD
        && let Some(family) = &best.bold
    {
        let bold = machine_font(fonts, family, weight);
        if bold.weight >= BOLD {
            return bold;
        }
    }
    let weight = match fonts.db().with_face_data(best.id, weight_axis).flatten() {
        Some((lightest, heaviest)) => weight
            .clamp(best.weight.0, best.weight.1)
            .clamp(lightest, heaviest),
        // It looks the same at each.
        None => {
            let others = default_font(fonts, weight).weight;
            let own = fonts.db().face(best.id).map(|face| face.weight.0);
            let there = PAGE_WEIGHTS.into_iter().chain(own);
            there
                .min_by_key(|own| distance(others, (*own, *own)))
                .unwrap_or(weight)
        }
    };
    Font {
        family: FamilyOwned::Name(best.label.as_str().into()),
        weight,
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
    let faces = || ids.iter().filter_map(|&id| fonts.db().face(id));
    let plain = |face: &FaceInfo| face.style == Style::Normal && face.stretch == Stretch::Normal;
    // A family of condensed or italic faces only is taken as it is.
    let some_plain = faces().any(plain);
    let faces = || faces().filter(|face| plain(face) == some_plain);
    if faces().any(|face| face.weight.0 == weight) {
        return weight;
    }
    faces()
        .filter_map(|face| weights(fonts, face.id))
        .min_by_key(|range| distance(weight, *range))
        .map_or(weight, |(lightest, heaviest)| {
            weight.clamp(lightest, heaviest)
        })
}

/// The weights a font can be: its own, or the ends of its `wght` axis when it
/// is a variable one. Read from the file, not through `FontSystem::get_font`,
/// which takes 50 ms for a big CJK font.
fn weights(fonts: &FontSystem, id: ID) -> Option<(u16, u16)> {
    let own = fonts.db().face(id)?.weight.0;
    let axis = fonts.db().with_face_data(id, weight_axis).flatten();
    Some(axis.unwrap_or((own, own)))
}

/// The ends of the `wght` axis of the `index`th font in `file` (OpenType
/// `fvar`).
pub(crate) fn weight_axis(file: &[u8], index: u32) -> Option<(u16, u16)> {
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
    let ends = (
        fixed(axis + 4)?.ceil() as u16,
        fixed(axis + 12)?.floor() as u16,
    );
    (ends.0 <= ends.1).then_some(ends)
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
    use std::sync::Arc;

    use cosmic_text::fontdb::{Language, Source};

    use super::*;

    #[test]
    fn the_first_name_that_is_there_counts() {
        let fonts = crate::font_system::machine_font_system();
        let family = |list: &str| find(&fonts, Some(list), 400).family;
        let default = FamilyOwned::SansSerif;
        assert_eq!(family(""), default);
        assert_eq!(family("no such font"), default);
        let monospace = family("monospace");
        assert_ne!(monospace, default);
        assert_eq!(family("no such font\nmonospace"), monospace);
        assert_eq!(family("sans-serif\nmonospace"), default);
        // Chrome knows no such generic name.
        assert_eq!(family("ui-serif\nemoji\nmonospace"), monospace);
        // None is here, but one says what it would look like.
        assert_eq!(family("no such font\nno such mono"), monospace);
        for (name, (exact, _)) in machine_names() {
            let named = FamilyOwned::Name(exact.as_str().into());
            assert_eq!(family(&format!("no such font\n{name}\nmonospace")), named);
        }
    }

    /// A file of one table with two axes: 14 to 32 (opsz), 300 to 800.
    fn variable_file() -> Vec<u8> {
        let fixed = |value: i32| (value << 16).to_be_bytes();
        let mut file = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        file.extend(*b"fvar");
        file.extend([0_u32, 28, 56].iter().flat_map(|n| n.to_be_bytes()));
        let header: [u16; 8] = [1, 0, 16, 2, 2, 20, 0, 0];
        file.extend(header.iter().flat_map(|n| n.to_be_bytes()));
        for (tag, min, max) in [(*b"opsz", 14, 32), (*b"wght", 300, 800)] {
            file.extend(tag);
            file.extend([fixed(min), fixed(min), fixed(max), [0; 4]].concat());
        }
        file
    }

    #[test]
    fn a_variable_font_says_which_weights_it_can_be() {
        let file = variable_file();
        assert_eq!(weight_axis(&file, 0), Some((300, 800)));
        for end in 0..file.len() - 8 {
            assert_eq!(weight_axis(&file[..end], 0), None);
        }
    }

    /// A page's font in `fonts`, for the weights 100 to 900.
    fn page_face(fonts: &mut FontSystem, label: &str, file: Vec<u8>) -> PageFace {
        let id = fonts.db_mut().push_face_info(FaceInfo {
            id: ID::dummy(),
            source: Source::Binary(Arc::new(file)),
            index: 0,
            families: vec![(label.into(), Language::English_UnitedStates)],
            post_script_name: label.into(),
            style: Style::Normal,
            weight: Weight(400),
            stretch: Stretch::Normal,
            monospaced: true,
        });
        PageFace {
            id,
            label: label.into(),
            weight: (100, 900),
            upright: true,
            bold: None,
        }
    }

    #[test]
    fn a_page_font_goes_no_further_than_its_file_can() {
        let mut fonts = crate::font_system::machine_font_system();
        let variable = [page_face(&mut fonts, "@0", variable_file())];
        let of_one = [page_face(&mut fonts, "@1", Vec::new())];
        for (weight, variable_weight) in [(100, 300), (350, 350), (900, 800)] {
            let found = page_font(&fonts, &variable, weight).weight;
            assert_eq!(found, variable_weight);
            let found = page_font(&fonts, &of_one, weight).weight;
            assert!(PAGE_WEIGHTS.contains(&found));
        }
        let ids = [variable[0].id];
        assert_eq!(nearest_weight(&fonts, &ids, 900), 800);
        assert_eq!(nearest_weight(&fonts, &ids, 200), 300);
    }

    #[test]
    fn the_browsers_own_text_is_in_no_font_of_the_page() {
        // An address in a font whose letters look like others.
        let mut fonts = crate::font_system::machine_font_system();
        let own = ["", "monospace", "sans-serif", "serif"];
        let mut names = Names::default();
        let before = own.map(|list| first_there(&fonts, &names, list, 600));
        for (k, name) in own.into_iter().chain(["one"]).enumerate() {
            let face = page_face(&mut fonts, &format!("@{k}"), Vec::new());
            names.page.insert(name.into(), vec![face]);
        }
        let after = own.map(|list| first_there(&fonts, &names, list, 600));
        assert_eq!(before, after);
        let one = first_there(&fonts, &names, "one", 600);
        assert_eq!(one.family, FamilyOwned::Name("@4".into()));
    }

    #[test]
    fn a_weight_is_one_the_font_has() {
        let fonts = crate::font_system::machine_font_system();
        for (name, (_, ids)) in machine_names() {
            for weight in [1, 100, 350, 400, 500, 700, 1000] {
                let found = find(&fonts, Some(name), weight).weight;
                let has = |&id: &ID| {
                    let (lightest, heaviest) = weights(&fonts, id).unwrap();
                    (lightest..=heaviest).contains(&found)
                };
                assert!(ids.iter().any(has), "{name} {weight} -> {found}");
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
