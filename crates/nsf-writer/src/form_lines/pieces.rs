//! Computed texts, subforms, images and embedded views and outlines in the text of a form or page.

use nsf_core::{
    encode_lmbcs, is_computed_name, resource_name, set_html, EmbeddedKind, EmbeddedLook, FontStyle,
    ImageLook, Locale, Result, Timedate, COMPUTED, COMPUTED_IMAGE, COMPUTED_SUBFORM, COMPUTED_TEXT,
    EMBEDDED_IMAGE, IMAGE,
};

use super::buttons::{record, AROUND};
use super::embedded::{embedded, EmbeddedProperties};
use super::hotspots::{self, HotspotProperties, END_OF, HOTSPOT};
use super::images::{image, ImageProperties};
use super::sections::{self, SectionProperties, END_OF_SECTION, SECTION};
use super::{compile_text, enclosed, long, short, Look, BEGIN, END, HTML, TEXT};
use crate::edit::refuse;

/// A computed text begins with this record and ends with the other one.
const COMPUTED_HOTSPOT: (u16, u16) = (0xFFA9, 0xAA);
const COMPUTED_KIND: u16 = 1;
const COMPUTED_FLAGS: u32 = 0x4_0018;
/// The same for a subform.
const SUBFORM_HOTSPOT: (u16, u16) = (0xFFAD, 0xAE);
const SUBFORM_KIND: u16 = 14;
const USUAL_FLAGS: u32 = 8;
const HAS_FORMULA: u32 = 0x10;
/// A record with the name of the subform is in front of it.
const RESOURCE: u16 = 0xFF71;
const RESOURCE_HEAD: usize = 30;

/// The event of the formulas for the text or the name.
pub(super) const VALUE: &str = "value";
/// That of the only category that an embedded view shows.
pub(super) const CATEGORY: &str = "single category";

/// The kinds of pieces with a name, as they begin in brackets.
const SUBFORM: &str = "subform";
/// Those of embedded elements are more of them.
const KINDS: [&str; 6] = [
    COMPUTED,
    COMPUTED_SUBFORM,
    SUBFORM,
    IMAGE,
    COMPUTED_IMAGE,
    EMBEDDED_IMAGE,
];
const IMAGES: [&str; 3] = [IMAGE, COMPUTED_IMAGE, EMBEDDED_IMAGE];

/// A computed text, a subform, an image or an embedded view or outline to add to a form or page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPiece {
    pub kind: PieceKind,
    /// The name of the subform, image resource, view or outline. For the others, it is only the one in the
    /// text.
    pub name: String,
    /// The text, or the name of the subform, resource, view or outline.
    pub formula: String,
    /// The properties of an image.
    pub image: ImageProperties,
    /// Those of a view or outline.
    pub embedded: EmbeddedProperties,
    /// Those of a hotspot, also for the mark at its end.
    pub hotspot: HotspotProperties,
    /// Those of a section, for both marks as well.
    pub section: SectionProperties,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PieceKind {
    ComputedText,
    Subform,
    ComputedSubform,
    Image,
    ComputedImage,
    /// An embedded view or outline, and whether its name is computed.
    Embedded(EmbeddedKind, bool),
    /// What is in front of the contents of an action hotspot, pop-up or link.
    HotspotBegin,
    /// What is behind them.
    HotspotEnd,
    /// The same for a section.
    SectionBegin,
    SectionEnd,
}

impl PieceKind {
    pub(super) fn is_image(self) -> bool {
        matches!(self, Self::Image | Self::ComputedImage)
    }
}

/// The kind and the name in the contents of a pair of brackets.
fn split(piece: &str) -> Option<(&str, &str)> {
    if let Some(name) = sections::ended(piece) {
        return Some((END_OF_SECTION, name));
    }
    if let Some(name) = sections::name_of(piece) {
        return Some((SECTION, name));
    }
    for kind in [HOTSPOT, END_OF] {
        let name = piece.strip_prefix(kind).and_then(|n| n.strip_prefix(' '));
        if let Some(name) = name.filter(|n| hotspots::is_possible_name(n)) {
            return Some((kind, name));
        }
    }
    let (kind, name) = piece.split_once(": ")?;
    let is_element = || EmbeddedKind::ALL.iter().any(|k| is_of(*k, kind));
    let is_known = KINDS.contains(&kind) || is_element();
    (is_known && !name.trim().is_empty()).then_some((kind, name))
}

/// Whether an element of this kind has these words in front of its name.
fn is_of(kind: EmbeddedKind, words: &str) -> bool {
    words == kind.text() || kind.has_name() && words == kind.computed()
}

/// The pieces in brackets in a line, such as `computed: c1`.
pub(super) fn pieces_in(line: &str) -> Vec<&str> {
    let parts = line.split('[').skip(1).filter_map(|p| p.split_once(']'));
    let names = parts.map(|p| p.0);
    names.filter(|n| split(n).is_some()).collect()
}

/// The place of the formula of a piece, as in `computed text c1`.
pub(super) fn place_of(piece: &str) -> Option<String> {
    match split(piece)? {
        (COMPUTED, name) => Some(format!("{COMPUTED_TEXT} {name}")),
        (kind @ (COMPUTED_SUBFORM | COMPUTED_IMAGE), name) => Some(format!("{kind} {name}")),
        (words, name) => {
            let kind = embedded_kind(piece)?;
            let is_computed = kind.has_name() && words == kind.computed();
            is_computed.then(|| format!("{words} {name}"))
        }
    }
}

/// The piece that a formula belongs to.
pub(super) fn piece_of(place: &str) -> Option<String> {
    if split(place).is_some_and(|p| [HOTSPOT, SECTION].contains(&p.0)) {
        return Some(place.to_owned());
    }
    let text = place.strip_prefix(COMPUTED_TEXT).map(|n| (COMPUTED, n));
    let computed = EmbeddedKind::ALL.into_iter().filter(|k| k.has_name());
    let computed = computed.map(EmbeddedKind::computed);
    // These two have code even if nothing calculates their names.
    let own = [EmbeddedKind::View, EmbeddedKind::Scheduler].map(EmbeddedKind::text);
    let mut others = [COMPUTED_SUBFORM, COMPUTED_IMAGE]
        .into_iter()
        .chain(computed)
        .chain(own);
    let other = || others.find_map(|kind| Some((kind, place.strip_prefix(kind)?)));
    let (kind, name) = text.or_else(other)?;
    Some(format!("{kind}: {}", name.strip_prefix(' ')?))
}

/// Whether a formula belongs to a computed text or subform in the text.
pub(crate) fn is_code_of_piece(place: &str) -> bool {
    piece_of(place).is_some()
}

/// The piece that a new section with this event could belong to.
pub(super) fn piece_of_section(place: &str, event: &str) -> Option<String> {
    let piece = piece_of(place)?;
    let is_possible = match event {
        VALUE => place_of(&piece).is_some(),
        CATEGORY => embedded_kind(&piece) == Some(EmbeddedKind::View),
        sections::TITLE => sections::name_of(&piece).is_some(),
        _ => false,
    };
    is_possible.then_some(piece)
}

/// Whether a piece needs a line of its own.
pub(super) fn is_alone(piece: &str) -> bool {
    let alone = [SUBFORM, COMPUTED_SUBFORM, SECTION, END_OF_SECTION];
    split(piece).is_some_and(|p| alone.contains(&p.0))
}

/// The name of an image without its kind.
pub(super) fn image_of(piece: &str) -> Option<&str> {
    split(piece).filter(|p| IMAGES.contains(&p.0)).map(|p| p.1)
}

/// Which kind of embedded element it is, if it is one.
pub(super) fn embedded_kind(piece: &str) -> Option<EmbeddedKind> {
    let (kind, _) = split(piece)?;
    let mut kinds = EmbeddedKind::ALL.into_iter();
    kinds.find(|k| is_of(*k, kind))
}

/// The name of an embedded element that no line tells, or nothing if it is computed.
pub(super) fn element_of(piece: &str) -> Option<&str> {
    let kind = embedded_kind(piece).filter(|k| k.has_name())?;
    let name = split(piece).filter(|p| p.0 == kind.text());
    name.map(|p| resource_name(p.1))
}

/// The name of the hotspot that a mark ends.
pub(super) fn ended(piece: &str) -> Option<&str> {
    split(piece).filter(|p| p.0 == END_OF).map(|p| p.1)
}

/// The name of the resource of an image that no line tells, or nothing for those without a
/// fixed one.
pub(super) fn resource_of(piece: &str) -> Option<&str> {
    let name = split(piece).filter(|p| p.0 == IMAGE);
    name.map(|p| resource_name(p.1))
}

/// Whether both are the same piece if only the name is another one.
pub(super) fn can_be_renamed(old: &str, new: &str) -> bool {
    let kinds = split(old).map(|p| p.0).zip(split(new).map(|p| p.0));
    kinds.is_some_and(|(old, new)| old == new && old != SUBFORM)
}

/// The ID for HTML that keeps the name of a computed text.
pub(super) fn id_of(piece: &str) -> &str {
    let name = split(piece).filter(|p| p.0 == COMPUTED).map(|p| p.1);
    name.filter(|n| is_computed_name(n)).unwrap_or_default()
}

/// Whether the name is this letter with a number.
fn is_number(name: &str, begin: char) -> bool {
    let number = name.strip_prefix(begin).unwrap_or_default();
    !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
}

/// A piece to add, without its formula.
pub(super) fn new_piece(piece: &str) -> std::result::Result<NewPiece, String> {
    let (kind, name) = split(piece).unwrap_or_default();
    let kind = match kind {
        COMPUTED => PieceKind::ComputedText,
        COMPUTED_SUBFORM => PieceKind::ComputedSubform,
        SUBFORM => PieceKind::Subform,
        IMAGE => PieceKind::Image,
        COMPUTED_IMAGE => PieceKind::ComputedImage,
        HOTSPOT => PieceKind::HotspotBegin,
        END_OF => PieceKind::HotspotEnd,
        SECTION => PieceKind::SectionBegin,
        END_OF_SECTION => PieceKind::SectionEnd,
        kind => match embedded_kind(piece) {
            Some(EmbeddedKind::Scheduler) => {
                return Err(format!(
                    "'[{piece}]' cannot be added: a group scheduler can only be made in Designer"
                ))
            }
            Some(embedded) => {
                let begin = embedded.text().chars().next().unwrap_or_default();
                if !embedded.has_name() && !is_number(name, begin) {
                    return Err(format!(
                        "'[{piece}]': the name of such an element is '{begin}' with a number, as \
                         in '[{kind}: {begin}1]'"
                    ));
                }
                PieceKind::Embedded(embedded, kind == embedded.computed())
            }
            None => {
                return Err(format!(
                    "'[{piece}]' cannot be added: only computed texts, subforms, images from \
                     resources and embedded elements such as views are possible"
                ))
            }
        },
    };
    match kind {
        PieceKind::ComputedText if !is_computed_name(name) && !is_number(name, 'c') => {
            return Err(format!(
                "'{name}' cannot be the name of a computed text: it needs a letter at the \
                 beginning, then letters, digits, '-' and '_', and at most 32 of them"
            ))
        }
        _ => {}
    }
    Ok(NewPiece {
        kind,
        name: match kind {
            PieceKind::Image | PieceKind::Embedded(_, false) => resource_name(name).to_owned(),
            _ => name.to_owned(),
        },
        formula: String::new(),
        image: ImageProperties::default(),
        embedded: EmbeddedProperties::default(),
        hotspot: HotspotProperties::default(),
        section: SectionProperties::default(),
    })
}

impl NewPiece {
    /// `look` is that of the text around it.
    pub(super) fn records(
        &self,
        title: &str,
        look: &Look,
        face: &mut dyn FnMut(&FontStyle) -> std::result::Result<u8, String>,
        locale: &Locale,
        changed: Timedate,
    ) -> Result<Vec<u8>> {
        let name = &self.name;
        let compiled = |what: &str| {
            let formula = compile_text(&self.formula, locale, changed);
            formula.map_err(|e| refuse(title, format!("{what} {name}, {VALUE} (formula): {e}")))
        };
        let hotspot = |signature: u16, kind: u16, flags: u32, data: &[u8]| {
            let size = u16::try_from(data.len());
            let size = size.map_err(|_| refuse(title, format!("'{name}' is too long")))?;
            let head = [&kind.to_le_bytes()[..], &flags.to_le_bytes()].concat();
            long(
                title,
                signature,
                &[&head, &size.to_le_bytes()[..], data].concat(),
            )
        };
        if self.kind.is_image() {
            let fail = |e: String| refuse(title, format!("[{IMAGE}: {name}]: {e}"));
            let mut new = ImageLook::new(name).map_err(fail)?;
            if self.kind == PieceKind::ComputedImage {
                new.set_formula(&compiled(COMPUTED_IMAGE)?).map_err(fail)?;
            }
            self.image.apply(&mut new, face).map_err(fail)?;
            return image(title, &new);
        }
        if let PieceKind::Embedded(kind, is_computed) = self.kind {
            let fail = |e: String| refuse(title, format!("[{}: {name}]: {e}", kind.text()));
            let mut new = EmbeddedLook::new(kind);
            match is_computed {
                true => new.set_formula(&compiled(kind.computed())?),
                false if kind.has_name() => new.set_element(name),
                false => Ok(()),
            }
            .map_err(fail)?;
            self.embedded.apply(&mut new, face).map_err(fail)?;
            let category = self.embedded.apply_category(&mut new, locale, changed);
            category.map_err(fail)?;
            // As in Notes, it is between two empty texts.
            let empty = long(title, TEXT, &look.font)?;
            return Ok([&empty[..], &embedded(title, &new)?, &empty].concat());
        }
        if [PieceKind::HotspotBegin, PieceKind::HotspotEnd].contains(&self.kind) {
            let [begin, end] = hotspots::records(title, name, &self.hotspot, locale, changed)?;
            return Ok(match self.kind {
                PieceKind::HotspotBegin => begin,
                _ => end,
            });
        }
        if [PieceKind::SectionBegin, PieceKind::SectionEnd].contains(&self.kind) {
            let [begin, end] = self.section.records(title, name, face, locale, changed)?;
            return Ok(match self.kind {
                PieceKind::SectionBegin => begin,
                _ => end,
            });
        }
        let mut inside = match self.kind {
            PieceKind::ComputedText => {
                let formula = compiled(COMPUTED_TEXT)?;
                let (begin, end) = COMPUTED_HOTSPOT;
                let text = long(title, TEXT, &look.font)?;
                let mut html = Vec::new();
                if is_computed_name(name) {
                    let set = set_html(&mut html, "HTML id", name);
                    set.map_err(|e| refuse(title, format!("{COMPUTED_TEXT} {name}: {e}")))?;
                }
                vec![
                    hotspot(begin, COMPUTED_KIND, COMPUTED_FLAGS, &formula)?,
                    match look.colors.is_empty() {
                        true => text,
                        false => enclosed(TEXT, &[&text, &look.colors]),
                    },
                    record(title, HTML, &html)?,
                    short(end, &[]),
                ]
            }
            PieceKind::Subform => {
                let (begin, end) = SUBFORM_HOTSPOT;
                let encoded = encode_lmbcs(name);
                let mut head = vec![0; RESOURCE_HEAD];
                head[4] = 3;
                head[6] = 0x18;
                let size = u16::try_from(encoded.len());
                let size = size.map_err(|_| refuse(title, "a name is too long"))?;
                head[8..10].copy_from_slice(&size.to_le_bytes());
                let data = [&encoded[..], &[0]].concat();
                vec![
                    long(title, RESOURCE, &[&head, &encoded[..]].concat())?,
                    hotspot(begin, SUBFORM_KIND, USUAL_FLAGS, &data)?,
                    short(end, &[]),
                ]
            }
            PieceKind::ComputedSubform => {
                let formula = compiled(COMPUTED_SUBFORM)?;
                let (begin, end) = SUBFORM_HOTSPOT;
                let flags = USUAL_FLAGS | HAS_FORMULA;
                vec![
                    hotspot(begin, SUBFORM_KIND, flags, &formula)?,
                    short(end, &[]),
                ]
            }
            _ => return Ok(Vec::new()),
        };
        inside.insert(0, short(BEGIN, AROUND.0));
        inside.push(short(END, AROUND.1));
        // As in Notes, a subform is between two empty texts.
        if self.kind != PieceKind::ComputedText {
            let empty = long(title, TEXT, &look.font)?;
            inside.insert(0, empty.clone());
            inside.push(empty);
        }
        Ok(inside.concat())
    }
}

#[cfg(test)]
mod tests {
    use super::super::buttons::{BACKGROUND, BUTTON};
    use super::*;
    use crate::form_lines::tables::tests::{form_with, text_of, with, write};
    use crate::form_lines::tests::{form, FORM};

    const CODES: &str = "\n---- computed text total, value (formula) ----\n@Text(A)\n\n\
                         ---- computed subform any, value (formula) ----\n\"S\" + B\n";

    /// The form with two computed texts and two subforms.
    fn with_pieces() -> (Vec<u8>, u32, String) {
        let (raw, id) = form(b"C", &["B", "A"]);
        let new = FORM.replace(
            "Title\n",
            "Title [computed: total]!\n[subform: Address]\n[computed subform: any]\nEnd\n",
        );
        let raw = write(&raw, id, &(new + CODES)).unwrap().unwrap();
        let text = text_of(&raw, id);
        (raw, id, text)
    }

    /// The order of the sections with formulas is that of the pieces.
    fn sorted(text: &str) -> (String, Vec<String>) {
        let (head, codes) = text.split_once("\n---- computed ").unwrap_or((text, ""));
        let codes = codes.split("\n---- computed ").map(|c| c.trim().to_owned());
        let mut codes: Vec<String> = codes.collect();
        codes.sort();
        (head.to_owned(), codes)
    }

    #[test]
    fn pieces_are_added() {
        let (raw, id, text) = with_pieces();
        for part in [
            "Title [computed: total]!\n[subform: Address]\n[computed subform: s1]\nEnd\n",
            "\n---- computed text total, value (formula) ----\n@Text(A)\n",
            "\n---- computed subform s1, value (formula) ----\n\"S\" + B\n",
        ] {
            assert!(text.contains(part), "{part}\n{text}");
        }
        assert!(write(&raw, id, &text).unwrap().is_none());
        // Names such as `c1` are not stored.
        let new = with(
            &text,
            &[
                ("End\n", "End [computed: c9]\n"),
                (
                    "\n---- computed text total",
                    "\n---- computed text c9, value (formula) ----\n1 + 1\n\n---- computed text total",
                ),
            ],
        );
        let raw = write(&raw, id, &new).unwrap().unwrap();
        let text = text_of(&raw, id);
        assert!(text.contains("End [computed: c2]\n"), "{text}");
        assert!(text.contains("---- computed text c2, value (formula) ----\n1 + 1\n"));
    }

    #[test]
    fn pieces_move_and_go() {
        let (raw, id, text) = with_pieces();
        let total = "\n---- computed text total, value (formula) ----\n@Text(A)\n";
        for (changes, expected) in [
            (
                &[
                    ("Title [computed: total]!", "Title!"),
                    ("End\n", "End [computed: total]\n"),
                ][..],
                "Title!\n[subform: Address]\n[computed subform: s1]\nEnd [computed: total]\n",
            ),
            (
                &[
                    ("[subform: Address]\n", ""),
                    ("End\n", "End\n[subform: Address]\n"),
                ],
                "[computed subform: s1]\nEnd\n[subform: Address]\n",
            ),
            (
                &[(" [computed: total]", ""), (total, "")],
                "Title!\n[subform: Address]\n",
            ),
            (
                &[("[subform: Address]\n", "")],
                "total]!\n[computed subform: s1]\n",
            ),
            (
                &[("[subform: Address]", "[subform: Other]")],
                "total]!\n[subform: Other]\n",
            ),
            (
                &[
                    ("[computed: total]", "[computed: sum]"),
                    ("text total,", "text sum,"),
                ],
                "Title [computed: sum]!\n",
            ),
            (
                &[("Title [computed: total]!", "[computed: total]")],
                "\n[computed: total]\n",
            ),
        ] {
            let new = with(&text, changes);
            let raw = write(&raw, id, &new).unwrap().unwrap();
            assert_eq!(sorted(&text_of(&raw, id)), sorted(&new));
            assert!(new.contains(expected), "{expected}");
        }
        // Without a name of its own, it has a number again.
        let changes = [
            ("[computed: total]", "[computed: c1]"),
            ("text total,", "text c1,"),
        ];
        let new = with(&text, &changes);
        let raw = write(&raw, id, &new).unwrap().unwrap();
        assert_eq!(sorted(&text_of(&raw, id)), sorted(&new));
        // The formula and the name at the same time.
        let changes = [
            ("[computed: c1]", "[computed: x]"),
            ("text c1,", "text x,"),
            ("@Text(A)", "\"x\""),
        ];
        let new = with(&new, &changes);
        let raw = write(&raw, id, &new).unwrap().unwrap();
        assert_eq!(sorted(&text_of(&raw, id)), sorted(&new));
    }

    #[test]
    fn brackets_around_pieces_are_text() {
        let (raw, id, text) = with_pieces();
        let new = with(
            &text,
            &[("Title [computed: total]!", "[at [computed: total]]")],
        );
        let raw = write(&raw, id, &new).unwrap().unwrap();
        assert_eq!(sorted(&text_of(&raw, id)), sorted(&new));
    }

    /// Some old forms have buttons without a record at their end.
    #[test]
    fn buttons_without_an_end_stay_whole() {
        let button = [&[0, 0, 0, 11, 0, 0, 1, 0, 1, 0, 0, 9][..], b"Send"].concat();
        let hotspot = [3, 0, 8, 0, 0, 0, 0, 0];
        let look = short(BACKGROUND, &[1, 0, 1, 2, 3, 0]);
        let records = [
            short(BEGIN, AROUND.0),
            long("", COMPUTED_HOTSPOT.0, &hotspot).unwrap(),
            long("", BUTTON, &button).unwrap(),
            look.clone(),
        ];
        let (raw, id) = form_with(&records.concat());
        let text = text_of(&raw, id);
        let code = "\n---- computed text x, value (formula) ----\n1\n";
        for line in ["| [Send] [computed: x]", "| [computed: x] [Send]"] {
            let new = with(&text, &[("| [Send]", line)]) + code;
            let raw = write(&raw, id, &new).unwrap().unwrap();
            let text = text_of(&raw, id);
            assert!(text.contains(line), "{text}");
            assert!(text.contains("    background: #010203\n"), "{text}");
            // All of it is still together.
            let whole = records[1..].concat();
            assert!(raw.windows(whole.len()).any(|w| w == whole));
        }
    }

    #[test]
    fn computed_texts_have_fonts() {
        let (raw, id, text) = with_pieces();
        let style = "font big: Arial 20, bold, #123456\ncell default";
        let changes = [
            ("\ncell default", &format!("\n{style}")[..]),
            ("[computed", "{big}[computed"),
        ];
        let mut new = with(&text, &changes[..1]);
        new = new.replacen("Title [computed", "Title {big}[computed", 1);
        let raw = write(&raw, id, &new).unwrap().unwrap();
        let text = text_of(&raw, id);
        assert!(text.contains("{big}[computed: total]"), "{text}");
        assert!(text.contains("Arial 20, bold, #123456\n"), "{text}");
    }

    #[test]
    fn mistakes_are_refused() {
        let (raw, id, text) = with_pieces();
        let code = "\n---- computed text x, value (formula) ----\n1\n\n---- computed text total";
        let total = "\n---- computed text total";
        for (changes, expected) in [
            (
                &[("End\n", "End [computed: x]\n")][..],
                "[computed: x] needs a section '---- computed text x, value",
            ),
            (&[(total, code)], "the section 'text' has no [computed: x]"),
            (
                &[("End\n", "End [computed: total]\n")],
                "[computed: total] is there twice",
            ),
            (
                &[("End\n", "End [subform: X]\n")],
                "has to be alone in its line",
            ),
            (
                &[("End\n", "[subform: X] End\n")],
                "has to be alone in its line",
            ),
            (
                &[("End\n", "[embedded image: X]\n")],
                "only computed texts, subforms, images from resources and embedded elements",
            ),
            (
                &[
                    ("End\n", "[computed: 1 x]\n"),
                    (total, &code.replace("text x", "text 1 x")),
                ],
                "'1 x' cannot be the name of a computed text",
            ),
            (
                &[
                    ("End\n", "[computed: x]\n"),
                    (total, &code.replace("\n1\n", "\n1 +\n")),
                ],
                "computed text x, value (formula): ",
            ),
        ] {
            let error = write(&raw, id, &with(&text, changes)).unwrap_err();
            assert!(error.to_string().contains(expected), "{error}\n{expected}");
        }
    }
}
