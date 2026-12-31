//! The images and horizontal rules in the text of a form or page.

use std::ops::Range;

use nsf_core::pictures::{
    is_part_of_rule, ALIGNMENT, AROUND_IMAGE, AROUND_RULE, GRAPHIC, IMAGE_HEADER, IMAGE_RECORDS,
    RULE, RULE_COLOR, SIDE,
};
use nsf_core::{FontStyle, ImageLook, Result, RuleLook};

use super::plan::Plan;
use super::{long, short, Part, BEGIN, END, PARAGRAPH, TEXT};
use crate::edit::refuse;

/// The contents of the records around the areas of an image that can be clicked on.
const AREAS: [u8; 4] = [1, 0, 0xF4, 0xFF];

/// Properties of an image with their new values.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImageProperties {
    /// The size and the alignment, for [`ImageLook::set_words`].
    pub words: Option<String>,
    /// The others, for [`ImageLook::set`]. An empty value is the usual one.
    pub others: Vec<(String, String)>,
}

/// What is different in an image that stays.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImageChange {
    /// With its kind, such as `image: logo.gif`.
    pub name: String,
    pub properties: ImageProperties,
}

impl ImageProperties {
    pub(super) fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// `face` returns the number of a typeface.
    pub(super) fn apply(
        &self,
        look: &mut ImageLook,
        face: &mut dyn FnMut(&FontStyle) -> std::result::Result<u8, String>,
    ) -> std::result::Result<(), String> {
        // The resource is the first one, as another one has another size.
        let is_resource = |p: &&(String, String)| p.0 == "resource";
        for (key, value) in self.others.iter().filter(is_resource) {
            look.set(key, value, face)?;
        }
        if let Some(words) = &self.words {
            look.set_words(words)?;
        }
        for (key, value) in self.others.iter().filter(|p| !is_resource(p)) {
            look.set(key, value, face)?;
        }
        Ok(())
    }
}

/// One of the records of an image.
fn record(title: &str, signature: u16, body: &[u8]) -> Result<Vec<u8>> {
    match signature {
        _ if body.is_empty() => Ok(Vec::new()),
        GRAPHIC | IMAGE_HEADER => {
            // A length of 32 bits.
            let len = body.len() as u32 + 6;
            let mut out = [&[signature as u8, 0], &len.to_le_bytes()[..], body].concat();
            out.resize(out.len().next_multiple_of(2), 0);
            Ok(out)
        }
        ALIGNMENT | SIDE => Ok(short(signature, body)),
        _ => long(title, signature, body),
    }
}

/// All records of a new image.
pub(super) fn image(title: &str, look: &ImageLook) -> Result<Vec<u8>> {
    let mut out = short(BEGIN, &AROUND_IMAGE);
    for (signature, body) in look.parts() {
        out.extend(record(title, signature, body)?);
    }
    out.extend(short(END, &AROUND_IMAGE));
    Ok(out)
}

/// All records of a horizontal rule, given by what is in the brackets.
pub(super) fn rule(title: &str, text: &str) -> Result<Vec<u8>> {
    let look = RuleLook::parse(text).map_err(|e| refuse(title, e))?;
    let (rule, color) = look.records();
    let rule = long(title, RULE, &rule)?;
    if color.is_empty() {
        return Ok(rule);
    }
    let around = [short(BEGIN, &AROUND_RULE), short(END, &AROUND_RULE)];
    Ok([
        &around[0][..],
        &rule,
        &short(RULE_COLOR, &color),
        &around[1],
    ]
    .concat())
}

impl Plan<'_, '_> {
    /// The records of an image or a horizontal rule, if this one begins it.
    pub(super) fn picture(&self, at: usize) -> Option<Range<usize>> {
        let parts = &self.body.parts;
        let around = match parts[at].signature {
            GRAPHIC => AROUND_IMAGE,
            RULE => AROUND_RULE,
            _ => return None,
        };
        let is_enclosed =
            at > 0 && parts[at - 1].signature == BEGIN && parts[at - 1].body == around;
        let is_own = |part: &Part<'_>| match parts[at].signature {
            GRAPHIC => IMAGE_RECORDS.contains(&part.signature),
            _ => is_enclosed && is_part_of_rule(part.signature, part.body),
        };
        // The attributes for HTML can also be those of the hotspot around it.
        let is_end = |i: usize| self.hotspots.iter().any(|h| h.end.start == i);
        let end = (at + 1..parts.len()).find(|i| !is_own(&parts[*i]) || is_end(*i));
        let end = end.unwrap_or(parts.len());
        match is_enclosed {
            true => Some(at - 1..end + 1),
            false => Some(at..end),
        }
    }

    /// The words of a horizontal rule.
    pub(super) fn rule_text(&self, at: usize) -> Option<String> {
        let parts = &self.body.parts;
        let color = self.picture(at)?;
        let color = { color }.find(|i| *i > at && parts[*i].signature == RULE_COLOR);
        let color = color.map_or(&[][..], |i| parts[i].body);
        Some(RuleLook::read(parts[at].body, color)?.to_string())
    }

    pub(super) fn remove_rule(&mut self, at: usize) {
        for i in self.picture(at).into_iter().flatten() {
            self.replaced[i] = Some(Vec::new());
        }
    }

    /// The end of the areas to click on, which follow an image that ends here.
    pub(super) fn end_of_areas(&self, end: usize) -> Option<usize> {
        let parts = self.body.parts.get(end..)?;
        let is_areas = |signature, p: &Part<'_>| p.signature == signature && p.body == AREAS;
        parts.first().filter(|p| is_areas(BEGIN, p))?;
        let mut parts = parts.iter().take_while(|p| p.signature != PARAGRAPH);
        Some(end + parts.position(|p| is_areas(END, p))? + 1)
    }

    /// A link needs something to click on, and the areas of an image need the image.
    pub(super) fn check_link(&self, name: &str, image: &Range<usize>) -> Result<()> {
        if self.end_of_areas(image.end).is_some() {
            return self.fail(format!(
                "[{name}] has areas to click on; it cannot be moved or removed, but it can get \
                 another resource"
            ));
        }
        let parts = &self.body.parts;
        let Some(link) = self.hotspot(image.start) else {
            return Ok(());
        };
        let mut others = link.filter(|i| !image.contains(i));
        let is_shown = |i: usize| match parts[i].signature {
            TEXT => !self.text(i).trim().is_empty(),
            GRAPHIC => !self.is_removed(i),
            _ => false,
        };
        match others.any(is_shown) {
            true => Ok(()),
            false => self.fail(format!(
                "[{name}] is all that a link shows, so it cannot be moved or removed; it can get \
                 another name in the same line"
            )),
        }
    }

    /// Give an image other properties.
    pub(super) fn change_image(
        &mut self,
        change: &ImageChange,
        face: &mut dyn FnMut(&FontStyle) -> std::result::Result<u8, String>,
    ) -> Result<()> {
        let name = &change.name;
        let found = self.pieces.get(name).copied();
        let Some((at, range)) = found.and_then(|at| Some((at, self.picture(at)?))) else {
            return self.fail(format!("has no [{name}]"));
        };
        let parts = &self.body.parts;
        let mut old = ImageLook::default();
        // Without the records around it.
        let own = at..range.end - usize::from(range.start < at);
        for i in own.clone() {
            if let Some(part) = old.part_mut(parts[i].signature) {
                *part = parts[i].body.to_vec();
            }
        }
        let mut new = old.clone();
        let applied = change.properties.apply(&mut new, face);
        applied.map_err(|e| refuse(self.title, format!("[{name}]: {e}")))?;
        let find = |signature: u16| own.clone().find(|i| parts[*i].signature == signature);
        let mut edits = Vec::new();
        for (number, (signature, body)) in new.parts().into_iter().enumerate() {
            if old.parts()[number].1 == body {
                continue;
            }
            // The next one of those that come later.
            let later = new.parts().into_iter().skip(number + 1);
            let next = later.filter_map(|p| find(p.0)).min().unwrap_or(own.end);
            edits.push((find(signature), next, record(self.title, signature, body)?));
        }
        if range.start == at && !edits.is_empty() {
            // Notes ignores some of them without the records around them.
            let mut all: Vec<Vec<u8>> = own.clone().map(|i| parts[i].raw.to_vec()).collect();
            let mut added = Vec::new();
            for (present, _, record) in edits {
                match present {
                    Some(i) => all[i - at] = record,
                    None => added.extend(record),
                }
            }
            for part in &mut all {
                part.resize(part.len().next_multiple_of(2), 0);
            }
            all[0].splice(..0, short(BEGIN, &AROUND_IMAGE));
            let last = all.len() - 1;
            all[last].extend([added, short(END, &AROUND_IMAGE)].concat());
            for (i, part) in own.zip(all) {
                self.replaced[i] = Some(part);
            }
            return Ok(());
        }
        for (present, place, record) in edits {
            match present {
                Some(i) => self.replaced[i] = Some(record),
                None => self.insert(place, &record),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form_lines::tables::tests::{form_with, text_of, with, write};
    use crate::form_lines::tests::{form, FORM};

    const HOTSPOT: (u16, u16) = (0xFFA9, 0xAA);

    /// Changes the text, which has to be the same afterwards.
    fn changed(raw: &[u8], id: u32, new: &str) -> Vec<u8> {
        let raw = write(raw, id, new).unwrap().unwrap();
        let own = text_of(&raw, id);
        let lines = own.lines().zip(new.lines());
        let other: Vec<_> = lines.filter(|(a, b)| a != b).collect();
        assert_eq!(other, []);
        assert_eq!(own.len(), new.len());
        raw
    }

    fn with_images() -> (Vec<u8>, u32, String) {
        let (raw, id) = form(b"C", &["B", "A"]);
        let new = FORM.replace(
            "Title\n",
            "Title [image: a.gif]!\n[horizontal rule: 50% wide, red]\n\
             [computed image: i1] and [image: a.gif (2)]\n",
        );
        let new = new
            + "\n---- images ----\na.gif: 2cm wide, 1cm high, middle\n    alternate text: A\n    \
               caption: B\n    caption font: Arial 12, bold, red\na.gif (2):\n    HTML id: x\n\
               \n---- computed image i1, value (formula) ----\n\"b\" + A\n";
        let raw = write(&raw, id, &new).unwrap().unwrap();
        let text = text_of(&raw, id);
        for part in [
            "Title [image: a.gif]!\n[horizontal rule: 50% wide, red]\n[computed image: i1] and \
             [image: a.gif (2)]\n",
            "\n---- images ----\na.gif: 2cm wide, 1cm high, middle\n    alternate text: A\n    \
             caption: B\n    caption font: Arial 12, bold, red\na.gif (2):\n    HTML id: x\n",
            "\n---- computed image i1, value (formula) ----\n\"b\" + A\n",
        ] {
            assert!(text.contains(part), "{part}\n{text}");
        }
        assert!(write(&raw, id, &text).unwrap().is_none());
        (raw, id, text)
    }

    #[test]
    fn images_are_added_and_changed() {
        let (raw, id, text) = with_images();
        for changes in [
            &[("a.gif: 2cm wide, 1cm high, middle", "a.gif: left, top")][..],
            &[("    alternate text: A\n", "")],
            &[(
                "    caption: B\n    caption font: Arial 12, bold, red\n",
                "",
            )],
            &[("caption: B\n", "caption: C\n    caption place: center\n")],
            &[("HTML id: x\n", "alternate text: y\n")],
            &[("a.gif (2):\n    HTML id: x\n", "")],
            &[("a.gif (2):\n", "a.gif (2): around\n")],
            &[("a.gif (2):\n", "i1: bottom\na.gif (2):\n")],
            &[("50% wide, red", "0.1cm high, red to blue, flat")],
            &[("[horizontal rule: 50% wide, red]", "[horizontal rule]")],
            &[("[horizontal rule: 50% wide, red]", "a [horizontal rule] b")],
            &[("[horizontal rule: 50% wide, red]\n", "")],
            &[("and", "and [horizontal rule] or")],
            &[("[image: a.gif (2)]", "[image: c]"), ("a.gif (2):", "c:")],
            &[("Title [image: a.gif]!", "[image: a.gif]")],
            &[("\"b\" + A", "\"c\"")],
        ] {
            changed(&raw, id, &with(&text, changes));
        }
        // Without the first one, the second one has the plain name.
        let new = with(
            &text,
            &[
                ("[image: a.gif]!", "[image: b.gif]!"),
                ("\na.gif: 2", "\nb.gif: 2"),
            ],
        );
        let raw_new = write(&raw, id, &new).unwrap().unwrap();
        assert_eq!(text_of(&raw_new, id), new.replace("a.gif (2)", "a.gif"));
        // The words can have another order and other names.
        let new = with(
            &text,
            &[
                ("50% wide, red", "red, 50.0cm wide"),
                (
                    "a.gif: 2cm wide, 1cm high, middle",
                    "a.gif: middle, 1.0cm high, 2cm wide",
                ),
            ],
        );
        let raw = write(&raw, id, &new).unwrap().unwrap();
        let expected = with(&text, &[("50% wide, red", "50cm wide, red")]);
        assert_eq!(text_of(&raw, id), expected);
        // The name of the resource can be another one than in the text.
        let new = with(
            &text,
            &[
                ("[image: a.gif (2)]", "[image: small]"),
                ("a.gif (2):\n", "small:\n    resource: d.gif\n"),
            ],
        );
        let raw = write(&raw, id, &new).unwrap().unwrap();
        let expected = new.replace("[image: small]", "[image: d.gif]");
        let expected = expected.replace("small:\n    resource: d.gif\n", "d.gif:\n");
        assert_eq!(text_of(&raw, id), expected);
    }

    #[test]
    fn images_move_and_go() {
        let (raw, id, text) = with_images();
        let list = "\n---- images ----\n";
        let at = text.find(list).unwrap();
        let end = at + text[at..].find("\n---- tables").unwrap();
        // The first one goes, so that the second one has the plain name.
        let new = with(
            &text,
            &[
                ("[image: a.gif]!", "!"),
                (&text[at..end], ""),
                ("[image: a.gif (2)]\n", "[image: a.gif (2)]\n"),
            ],
        );
        let raw_new = write(&raw, id, &new).unwrap().unwrap();
        let found = text_of(&raw_new, id);
        assert!(found.contains("Title !\n"), "{found}");
        assert!(found.contains(" and [image: a.gif]\n"), "{found}");
        assert!(!found.contains(list), "{found}");
        // To another line, with all of its properties.
        let new = with(
            &text,
            &[
                (" and [image: a.gif (2)]\n", "\n"),
                (
                    "\n[horizontal rule: 50% wide, red]\n",
                    "\n[horizontal rule: 50% wide, red]\nNew [image: a.gif (2)]\n",
                ),
            ],
        );
        changed(&raw, id, &new);
        // A line with only a rule and an image goes with its paragraph.
        let gone = with(&text, &[
            ("[horizontal rule: 50% wide, red]\n[computed image: i1] and [image: a.gif (2)]\n", ""),
            ("a.gif (2):\n    HTML id: x\n", ""),
            ("\n---- computed image i1, value (formula) ----\n\"b\" + A\n", ""),
        ]);
        changed(&raw, id, &gone);
    }

    /// Images in old elements have no records around them, and their own contents.
    #[test]
    fn images_without_an_enclosure() {
        let mut look = ImageLook::new("").unwrap();
        look.resource.clear();
        let mut records = record("", GRAPHIC, &look.graphic).unwrap();
        records.extend(record("", IMAGE_HEADER, &look.header).unwrap());
        records.extend([0x7C, 0, 12, 0, 0, 0, 1, 0, 1, 0, 7, 0]);
        let (raw, id) = form_with(&records);
        let text = text_of(&raw, id);
        assert!(text.contains("| [embedded image: e1]\n"), "{text}");
        let new = with(
            &text,
            &[
                ("| [embedded image: e1]\n", "| [embedded image: e1] x\n"),
                (
                    "\n---- tables",
                    "\n---- images ----\ne1: top\n    alternate text: old\n\n---- tables",
                ),
            ],
        );
        let raw = changed(&raw, id, &new);
        // Without them, Notes ignores the new properties.
        let begin = short(BEGIN, &AROUND_IMAGE);
        assert!(raw.windows(begin.len()).any(|w| w == begin));
        let moved = with(
            &new,
            &[
                ("| [embedded image: e1] x\n", "| x\n"),
                ("|| a\n", "|| a [embedded image: e1]\n"),
            ],
        );
        changed(&raw, id, &moved);
        let gone = with(
            &new,
            &[
                ("[embedded image: e1] x", "x"),
                ("\n---- images ----\ne1: top\n    alternate text: old\n", ""),
            ],
        );
        changed(&raw, id, &gone);
        let error = write(
            &raw,
            id,
            &with(
                &new,
                &[("| x", "| x")].map(|_| ("x\n", "x [embedded image: e2]\n")),
            ),
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("images from resources"),
            "{error}"
        );
    }

    #[test]
    fn images_keep_their_areas() {
        let records = [
            image("", &ImageLook::new("a.gif").unwrap()).unwrap(),
            short(BEGIN, &AREAS),
            long("", 0xFFF4, &[0; 26]).unwrap(),
            short(END, &AREAS),
        ];
        let (raw, id) = form_with(&records.concat());
        let text = text_of(&raw, id);
        let old = "| [image: a.gif]\n";
        for gone in ["| \n", "| x\n", "| [computed image: i1]\n"] {
            let mut new = with(&text, &[(old, gone)]);
            if gone.contains("i1") {
                new += "\n---- computed image i1, value (formula) ----\n\"b\"\n";
            }
            let error = write(&raw, id, &new).unwrap_err().to_string();
            assert!(error.contains("areas to click on"), "{error}");
        }
        // Another image can take its place, and a new text is behind the areas.
        let raw = changed(&raw, id, &with(&text, &[(old, "| [image: b.gif] x\n")]));
        let end = [short(END, &AREAS), TEXT.to_le_bytes().to_vec()].concat();
        assert!(raw.windows(end.len()).any(|w| w == end));
    }

    #[test]
    fn links_keep_their_image() {
        let link = [2, 0, 8, 0, 0, 0, 0, 0];
        let look = ImageLook::new("a.gif").unwrap();
        let records = [
            long("", HOTSPOT.0, &link).unwrap(),
            image("", &look).unwrap(),
            short(HOTSPOT.1, &[]),
        ];
        let (raw, id) = form_with(&records.concat());
        let text = text_of(&raw, id);
        assert!(text.contains("| [image: a.gif]\n"), "{text}");
        let raw_new = changed(
            &raw,
            id,
            &with(&text, &[("[image: a.gif]", "[image: b.gif]")]),
        );
        changed(
            &raw_new,
            id,
            &with(&text, &[("| [image: a.gif]", "| x [image: b.gif] y")]),
        );
        for new in ["|\n", "| x\n", "| [computed image: a.gif]\n"] {
            let new = with(&text, &[("| [image: a.gif]\n", new)])
                + "\n---- computed image a.gif, value (formula) ----\n1\n";
            let new = match new.contains("[computed") {
                true => new,
                false => with(
                    &new,
                    &[("\n---- computed image a.gif, value (formula) ----\n1\n", "")],
                ),
            };
            let error = write(&raw, id, &new).unwrap_err().to_string();
            assert!(error.contains("is all that a link shows"), "{error}");
        }
    }

    #[test]
    fn several_images_in_a_link() {
        let link = [2, 0, 8, 0, 0, 0, 0, 0];
        let images = ["a", "b", "c", "d"].map(|n| image("", &ImageLook::new(n).unwrap()).unwrap());
        let records = [
            long("", HOTSPOT.0, &link).unwrap(),
            images.concat(),
            short(HOTSPOT.1, &[]),
        ];
        let (raw, id) = form_with(&records.concat());
        let text = text_of(&raw, id);
        let old = "| [image: a][image: b][image: c][image: d]\n";
        for new in [
            "| [image: x][image: c][image: y]\n",
            "| [image: a][image: x][image: b]t[image: c][image: d]\n",
            "| [image: c][image: a][image: d][image: b]\n",
            "| n[image: a][horizontal rule][image: d][image: e]\n",
        ] {
            changed(&raw, id, &with(&text, &[(old, new)]));
        }
        let field = with(
            &text,
            &[(old, "| [image: a][N][image: b][image: c][image: d]\n")],
        )
        .replace(
            "\n---- tables",
            "\n---- fields ----\nN: text, editable\n\n---- tables",
        );
        let error = write(&raw, id, &field).unwrap_err().to_string();
        assert!(error.contains("cannot be put into a link"), "{error}");
    }

    #[test]
    fn lists_are_in_front_of_formulas() {
        let (raw, id, text) = with_images();
        let late = format!("{text}\n---- buttons ----\nA: rounded\n");
        let error = write(&raw, id, &late).unwrap_err().to_string();
        assert!(error.contains("'buttons' has to be in front"), "{error}");
    }

    #[test]
    fn mistakes_are_refused() {
        let (raw, id, text) = with_images();
        for (changes, expected) in [
            (
                &[("and", "[image: a.gif]")][..],
                "the second one is [image: a.gif (2)]",
            ),
            (
                &[("a.gif: 2cm wide", "a.gif: 2cm long")],
                "image a.gif: '2cm long' is not known",
            ),
            (
                &[("alternate text", "text")],
                "cannot be added to the image a.gif",
            ),
            (&[("i1, value", "i2, value")], "is missing"),
            (
                &[("and", "and [computed image: n]")],
                "needs a section '---- computed image n, value",
            ),
            (&[("a.gif (2):", "b.gif:")], "the image b.gif has no place"),
            (&[("a.gif (2):\n", "a.gif (2)\n")], "is no image"),
            (
                &[("a.gif (2):\n", "a.gif (2):\na.gif (2):\n")],
                "twice in the section 'images'",
            ),
            (
                &[("50% wide, red", "50% wide, reddish")],
                "is not known for a horizontal rule",
            ),
            (
                &[("HTML id: x\n", "HTML id: x\ni1:\n    resource: x\n")],
                "has no resource with a fixed name",
            ),
        ] {
            let error = write(&raw, id, &with(&text, changes)).unwrap_err();
            assert!(error.to_string().contains(expected), "{error}\n{expected}");
        }
    }
}
