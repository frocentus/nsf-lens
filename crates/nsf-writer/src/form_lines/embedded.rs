//! The views and outlines in the text of a form or page.

use nsf_core::embedded::{ELEMENT, PLACEHOLDER, TARGET};
use nsf_core::{
    EmbeddedKind, EmbeddedLook, FontStyle, Locale, Result, Timedate, LINK_ICON, NUMBERED_LINK,
};

use super::plan::Plan;
use super::{buttons, compile_text, long, pieces, short, Part, BEGIN, END};
use crate::edit::refuse;
use crate::links::icon_ids;

const ELEMENT_END: u16 = 0xAE;

/// Properties of an embedded view or outline with their new values.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EmbeddedProperties {
    /// The size and the options, for [`EmbeddedLook::set_words`].
    pub words: Option<String>,
    /// The others, for [`EmbeddedLook::set`]. An empty value is the usual one.
    pub others: Vec<(String, String)>,
    /// The formula for the only category that a view shows. An empty one is none.
    pub category: Option<String>,
}

/// What is different in an embedded view or outline that stays.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EmbeddedChange {
    /// With its kind, such as `view: Orders`.
    pub name: String,
    pub properties: EmbeddedProperties,
    /// The icon of a link as it was, with its IDs. They are not always among its records.
    pub icon: Option<EmbeddedLook>,
}

impl EmbeddedProperties {
    pub(super) fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// All but the formula. `face` returns the number of a typeface.
    pub(super) fn apply(
        &self,
        look: &mut EmbeddedLook,
        face: &mut dyn FnMut(&FontStyle) -> std::result::Result<u8, String>,
    ) -> std::result::Result<(), String> {
        match &self.words {
            Some(words) if look.kind == EmbeddedKind::LinkIcon => {
                if look.words() != *words {
                    look.set_link_ids(&icon_ids(words)?);
                }
            }
            Some(words) => look.set_words(words)?,
            None => {}
        }
        for (key, value) in &self.others {
            look.set(key, value, face)?;
        }
        Ok(())
    }

    pub(super) fn apply_category(
        &self,
        look: &mut EmbeddedLook,
        locale: &Locale,
        changed: Timedate,
    ) -> std::result::Result<(), String> {
        let Some(text) = &self.category else {
            return Ok(());
        };
        let formula = match text.is_empty() {
            true => Vec::new(),
            false => compile_text(text, locale, changed)
                .map_err(|e| format!("{} (formula): {e}", pieces::CATEGORY))?,
        };
        look.set_category(&formula)
    }
}

/// All records of an embedded view or outline, in the order of Notes.
pub(super) fn embedded(title: &str, look: &EmbeddedLook) -> Result<Vec<u8>> {
    if look.kind == EmbeddedKind::LinkIcon {
        let [low, high] = LINK_ICON.to_le_bytes();
        let around = [0, 0, low, high];
        let parts = look.parts().into_iter().filter(|p| !p.1.is_empty());
        let parts = parts.map(|(signature, body)| long(title, signature, body));
        let inside = parts.collect::<Result<Vec<_>>>()?.concat();
        return Ok([short(BEGIN, &around), inside, short(END, &around)].concat());
    }
    let mut out = short(BEGIN, buttons::AROUND.0);
    let [low, high] = PLACEHOLDER.to_le_bytes();
    let around = [0, 0, low, high];
    let has_twistie = !look.twistie.is_empty();
    for (signature, body) in look.parts() {
        if has_twistie && signature == PLACEHOLDER {
            out.extend(short(BEGIN, &around));
        }
        if !body.is_empty() {
            out.extend(long(title, signature, body)?);
        }
        if has_twistie && signature == nsf_core::embedded::TWISTIE {
            out.extend(short(END, &around));
        }
    }
    out.extend(short(ELEMENT_END, &[]));
    out.extend(short(END, buttons::AROUND.1));
    Ok(out)
}

fn is_link_icon(part: &Part<'_>) -> bool {
    [LINK_ICON, NUMBERED_LINK].contains(&part.signature)
}

impl Plan<'_, '_> {
    /// The records of the icon of a link. Those around it can be missing.
    pub(super) fn icon(&self, at: usize) -> Option<std::ops::Range<usize>> {
        let parts = &self.body.parts;
        if !is_link_icon(&parts[at]) {
            return None;
        }
        let end = match parts.get(at + 1) {
            Some(next) if next.signature == TARGET => at + 2,
            _ => at + 1,
        };
        let [low, high] = parts[at].signature.to_le_bytes();
        let is_around = |i: usize, signature: u16| {
            let part = parts.get(i);
            part.is_some_and(|p| p.signature == signature && p.body == [0, 0, low, high])
        };
        let is_enclosed = at > 0 && is_around(at - 1, BEGIN) && is_around(end, END);
        Some(match is_enclosed {
            true => at - 1..end + 1,
            false => at..end,
        })
    }

    /// Give an embedded view or outline other properties.
    pub(super) fn change_embedded(
        &mut self,
        change: &EmbeddedChange,
        face: &mut dyn FnMut(&FontStyle) -> std::result::Result<u8, String>,
        locale: &Locale,
        changed: Timedate,
    ) -> Result<()> {
        let name = &change.name;
        let kind = pieces::embedded_kind(name);
        let Some((at, kind)) = self.pieces.get(name).copied().zip(kind) else {
            return self.fail(format!("has no [{name}]"));
        };
        let range = self.piece(name, at)?;
        let parts = &self.body.parts;
        let mut look = EmbeddedLook::empty(kind);
        let is_icon = kind == EmbeddedKind::LinkIcon;
        let mut is_known = parts[at].signature == ELEMENT || is_icon;
        for part in &parts[range.clone()] {
            if let Some(icon) = change.icon.as_ref().filter(|_| is_link_icon(part)) {
                look.body.clone_from(&icon.body);
                continue;
            }
            if [BEGIN, END, ELEMENT_END].contains(&part.signature) {
                continue;
            }
            match look.part_mut(part.signature).filter(|p| p.is_empty()) {
                Some(own) => *own = part.body.to_vec(),
                None => is_known = false,
            }
        }
        if !is_known || !look.is_complete() {
            return self.fail(format!(
                "[{name}] is stored in an unknown way and cannot be changed"
            ));
        }
        let properties = &change.properties;
        let applied = (properties.apply(&mut look, face))
            .and_then(|()| properties.apply_category(&mut look, locale, changed));
        applied.map_err(|e| refuse(self.title, format!("[{name}]: {e}")))?;
        let records = embedded(self.title, &look)?;
        for i in range {
            self.replaced[i] = Some(Vec::new());
        }
        self.replaced[at] = Some(records);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::form_lines::tables::tests::{text_of, with, write};
    use crate::form_lines::tests::{form, FORM};

    const VIEWS: &str = "\n---- embedded elements ----\n\
        view Orders: 100% wide, 5cm high, scrollbars, action bar\n    target frame: Main\n\
        view Orders (2): 8cm wide, as high as the window\n    double click frame: Other\n\
        computed view v1: 8.89cm wide, 5.08cm high\n    on the web: applet\n\
        outline Menu: as wide as its contents, as high as its contents, no twisties\n    \
        name: menu\n    opened: all\n    title: simple\n    title font: Arial 12, bold, red\n    \
        top level selected: blue\n    top level background image: \"a.gif\", tiled\n    \
        sublevel label: left, 1cm from the left\n\
        computed outline o1: 100% wide, 2.54cm high\n";
    const CODES: &str = "\n---- view Orders, single category (formula) ----\nA\n\
        \n---- computed view v1, value (formula) ----\n\"v\" + A\n\
        \n---- computed view v1, single category (formula) ----\n\"c\"\n\
        \n---- computed outline o1, value (formula) ----\n\"o\"\n";

    /// Changes the text, which has to be the same afterwards.
    fn changed(raw: &[u8], id: u32, new: &str) -> Vec<u8> {
        let raw = write(raw, id, new).unwrap().unwrap();
        let own = text_of(&raw, id);
        let lines = own.lines().zip(new.lines());
        let other: Vec<_> = lines.filter(|(a, b)| a != b).collect();
        assert_eq!(other, []);
        assert_eq!(own.len(), new.len());
        assert!(write(&raw, id, &own).unwrap().is_none());
        raw
    }

    fn with_embedded() -> (Vec<u8>, u32, String) {
        let (raw, id) = form(b"C", &["B", "A"]);
        let new = FORM.replace(
            "Title\n",
            "Title\n[view: Orders]\n[view: Orders (2)]\nSee [computed view: v1]!\n\
             [outline: Menu]\n[computed outline: o1]\nEnd\n",
        );
        let tables = new.find("\n---- tables").unwrap();
        let new = [&new[..tables], VIEWS, &new[tables..], CODES].concat();
        let raw = write(&raw, id, &new).unwrap().unwrap();
        let text = text_of(&raw, id);
        for part in [VIEWS, CODES] {
            assert!(text.contains(part), "{text}");
        }
        assert!(write(&raw, id, &text).unwrap().is_none());
        (raw, id, text)
    }

    #[test]
    fn views_and_outlines_are_added_and_changed() {
        let (raw, id, text) = with_embedded();
        let category = "\n---- view Orders, single category (formula) ----\nA\n";
        for changes in [
            &[("100% wide, 5cm high, scrollbars, action bar", "50% wide, as high as the window")][..],
            &[("5cm high, scrollbars, action bar", "6cm high, thin scrollbars, no header, transparent, calendar entries summarized, latest first")],
            &[("8cm wide, as high as the window", "9cm wide, 1cm high")],
            &[("    target frame: Main\n", "    name: x\n    target frame: Right\n    on the web: as in the view\n    lines on the web: 12\n    border: dotted 1px, red\n")],
            &[("    target frame: Main\n", "")],
            &[("as wide as its contents, as high as its contents, no twisties", "12 characters wide, 3cm high, no scrollbars, horizontal, flat, contents of views, one font")],
            &[("as wide as its contents, as high", "4cm wide, as high")],
            &[("    name: menu\n", "")],
            &[("    name: menu\n", "    name: mn\n    target frame: Main\n    root entry: \"Büro\"\n")],
            &[("    opened: all\n    title: simple\n", "    title: hierarchical\n    twistie image: \"twist.gif\"\n    image label: L\n    column width: 3cm\n    on the web: applet\n    background: gray\n    background image: \"b.gif\"\n")],
            &[("Arial 12, bold, red\n", "Courier New 9, red\n    title under the mouse: green\n    title background: yellow\n    title entry: 0.8cm high, 0.5cm from the left, 0.1cm from the top\n")],
            &[("\"a.gif\", tiled", "\"cd.gif\"")],
            &[("    top level background image: \"a.gif\", tiled\n", "")],
            &[("    sublevel label: left, 1cm from the left\n", "    sublevel font: sans-serif 8, italic\n    sublevel selected: red\n    sublevel under the mouse: #123456\n    sublevel background: white\n    sublevel background selected: blue\n    sublevel background under the mouse: #654321\n    sublevel entry: as high as its contents\n    sublevel image: bottom right, 0.1cm from the top\n")],
            &[(category, "")],
            &[(category, "\n---- view Orders, single category (formula) ----\n\"x\" + A\n")],
            &[("\"v\" + A", "\"w\"")],
            &[("[computed outline: o1]\n", ""), ("End\n", "End [computed outline: o1] here\n")],
            &[("[view: Orders (2)]\n", ""), ("view Orders (2): 8cm wide, as high as the window\n    double click frame: Other\n", "")],
            &[("[outline: Menu]", "[outline: Other]"), ("outline Menu:", "outline Other:")],
            &[("[view: Orders (2)]", "[view: By City]"), ("view Orders (2):", "view By City:")],
        ] {
            // The usual place is not told.
            let new = with(&text, changes);
            changed(&raw, id, &new);
        }
        // A view can get a category later.
        let without = with(&text, &[(category, "")]);
        let raw_without = changed(&raw, id, &without);
        changed(&raw_without, id, &text);
    }

    #[test]
    fn a_renamed_element_keeps_its_look() {
        let (raw, id, text) = with_embedded();
        // Its lines can have the old name, or the new one.
        let new = with(&text, &[("[outline: Menu]", "[outline: Other]")]);
        let raw = write(&raw, id, &new).unwrap().unwrap();
        let expected = with(
            &text,
            &[
                ("[outline: Menu]", "[outline: Other]"),
                ("outline Menu:", "outline Other:"),
            ],
        );
        assert_eq!(text_of(&raw, id), expected);
        // A name that the brackets cannot have.
        let new = with(
            &expected,
            &[("    name: menu\n", "    element: A [1]\n    name: menu\n")],
        );
        let raw = write(&raw, id, &new).unwrap().unwrap();
        assert!(text_of(&raw, id).contains("    element: A [1]\n"));
    }

    #[test]
    fn without_a_line_it_is_as_in_designer() {
        let (raw, id) = form(b"C", &["B", "A"]);
        let new = FORM.replace("Title\n", "Title\n[view: Orders]\n[outline: Menu]\n");
        let raw = write(&raw, id, &new).unwrap().unwrap();
        let text = text_of(&raw, id);
        let list = "\n---- embedded elements ----\nview Orders: 8.89cm wide, 5.08cm high\n\
                    outline Menu: 100% wide, 2.54cm high\n\n---- tables";
        assert!(text.contains(list), "{text}");
    }

    const CONTROLS: &str = "\n---- embedded elements ----\n\
        file upload f1: usual size\n    HTML id: file\n\
        date picker d1: 8cm wide, 5cm high, proportional\n    target frame: Main\n    \
        font: Arial 12, bold, blue\n    header color: red\n    background: #102030\n    \
        border: solid 1px\n\
        folder pane f1: usual size\n    font: Arial 12, bold, teal\n\
        navigator Nav: usual size\n    database: mail file\n\
        computed navigator n1: usual size\n\
        editor Customer: 100% wide, 5cm high, scrollbars\n    border: dotted 1px\n\
        computed editor e1: 8cm wide, 5.08cm high\n\
        link icon l1: document \"FEDCBA9876543210FEDCBA9876543210\" in view \
        \"0123456789ABCDEF0123456789ABCDEF\" in database 85255F6B:005A8AFA\n    comment: Note\n    \
        server: CN=S/O=X\n\
        link icon l2: database 85255F6B:005A8AFA\n";
    const CONTROL_CODES: &str = "\n---- computed navigator n1, value (formula) ----\n\"N\" + A\n\
        \n---- computed editor e1, value (formula) ----\n\"e\"\n";

    fn with_controls() -> (Vec<u8>, u32, String) {
        let (raw, id) = form(b"C", &["B", "A"]);
        let new = FORM.replace(
            "Title\n",
            "Title\nFile [file upload: f1] and [date picker: d1]\n[folder pane: f1]\n\
             [navigator: Nav] or [computed navigator: n1]\n[editor: Customer]\n\
             [computed editor: e1]\nSee [link icon: l1] and [link icon: l2]\nEnd\n",
        );
        let tables = new.find("\n---- tables").unwrap();
        let new = [&new[..tables], CONTROLS, &new[tables..], CONTROL_CODES].concat();
        let raw = write(&raw, id, &new).unwrap().unwrap();
        let text = text_of(&raw, id);
        for part in [CONTROLS, CONTROL_CODES] {
            assert!(text.contains(part), "{text}");
        }
        assert!(write(&raw, id, &text).unwrap().is_none());
        (raw, id, text)
    }

    #[test]
    fn other_elements_are_added_and_changed() {
        let (raw, id, text) = with_controls();
        for changes in [
            &[("    HTML id: file\n", "")][..],
            &[("8cm wide, 5cm high, proportional", "9cm wide, 6cm high")],
            &[
                ("8cm wide, 5cm high, proportional", "usual size"),
                ("    header color: red\n", ""),
            ],
            &[("    font: Arial 12, bold, blue\n", "")],
            &[("bold, teal", "italic, red")],
            &[("    database: mail file", "    database: 85255F6B:005A8AFA")],
            &[
                ("[navigator: Nav]", "[navigator: Other]"),
                ("navigator Nav:", "navigator Other:"),
            ],
            &[(
                "100% wide, 5cm high, scrollbars",
                "50% wide, as high as the window, thin scrollbars, without action bar",
            )],
            &[(
                "    border: dotted 1px\n",
                "    name: Detail\n    border: dotted 1px\n",
            )],
            &[("    border: dotted 1px\n", "")],
            &[("\"N\" + A", "\"Navigator\" + B")],
            &[(
                "    comment: Note\n    server: CN=S/O=X\n",
                "    anchor: there\n",
            )],
            &[(
                "link icon l2: database 85255F6B:005A8AFA",
                "link icon l2: view \"0123456789ABCDEF0123456789ABCDEF\" in database \
                 85255F6B:005A8AFA",
            )],
            &[(
                "See [link icon: l1] and [link icon: l2]",
                "See [link icon: l1] and more [link icon: l2]",
            )],
            &[
                (" and [link icon: l2]", ""),
                ("link icon l2: database 85255F6B:005A8AFA\n", ""),
            ],
            &[
                (" or [computed navigator: n1]", ""),
                ("computed navigator n1: usual size\n", ""),
                (
                    "---- computed navigator n1, value (formula) ----\n\"N\" + A\n\n",
                    "",
                ),
            ],
        ] {
            let new = with(&text, changes);
            assert_ne!(new, text);
            let raw = changed(&raw, id, &new);
            changed(&raw, id, &text);
        }
    }

    #[test]
    fn mistakes_in_other_elements_are_refused() {
        let (raw, id, text) = with_controls();
        let id_of_link = "link icon l2: database 85255F6B:005A8AFA";
        for (changes, expected) in [
            (
                &[("file upload f1: usual size", "file upload f1: 3cm wide")][..],
                "only 'usual size'",
            ),
            (
                &[("End\n", "[file upload: x]\n")],
                "the name of such an element is 'f' with a number",
            ),
            (
                &[("End\n", "[group scheduler: g1]\n")],
                "can only be made in Designer",
            ),
            (
                &[("End\n", "[link icon: l3]\n")],
                "[link icon: l3] needs a line",
            ),
            (
                &[("End\n", "[computed editor: e2]\n")],
                "needs a section '---- computed editor e2, value (formula) ----'",
            ),
            (&[("bold, blue\n", "bold, blau\n")], "date picker d1"),
            (
                &[("header color: red", "header color: rot")],
                "'rot' is no color",
            ),
            (
                &[("database: mail file", "database: names.nsf")],
                "'names.nsf' is no replica ID",
            ),
            (
                &[(id_of_link, "link icon l2: view \"Orders\"")],
                "leads to a document or a view by its universal ID",
            ),
            (
                &[(id_of_link, "link icon l2: document \"12\"")],
                "a document is given by its universal ID",
            ),
            (
                &[(id_of_link, "link icon l2: somewhere")],
                "'somewhere': a link icon leads to",
            ),
            (
                &[("    comment: Note", "    font: Arial 12")],
                "cannot be added to the embedded element link icon l1",
            ),
        ] {
            let new = with(&text, changes);
            let error = write(&raw, id, &new).unwrap_err().to_string();
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn mistakes_are_refused() {
        let (raw, id, text) = with_embedded();
        for (changes, expected) in [
            (
                &[("100% wide, 5cm", "wide, 5cm")][..],
                "view Orders: 'wide' is not possible for the view",
            ),
            (&[("100% wide, 5cm", "0cm wide, 5cm")], "is no width"),
            (&[("100% wide, 5cm", "8cm wide, 0cm")], "is no height"),
            (
                &[("100% wide, 5cm", "8cm wide, 9cm wide, 5cm")],
                "is a second size",
            ),
            (
                &[("scrollbars, action", "scrollbars, thin scrollbars, action")],
                "do not fit each other",
            ),
            (
                &[("    target frame: Main\n", "    opened: all\n")],
                "'opened: all' cannot be added to the embedded element view Orders",
            ),
            (&[("opened: all", "opened: x")], "possible are as saved"),
            (
                &[("title: simple", "title: x")],
                "possible are none, simple",
            ),
            (&[("\"a.gif\", tiled", "a.gif")], "'a.gif' is no image"),
            (
                &[("\"a.gif\", tiled", "\"a.gif\", x")],
                "'x' is not possible",
            ),
            (&[("left, 1cm from the left", "here")], "'here' is no place"),
            (&[("on the web: applet", "on the web: x")], "HTML, applet"),
            (
                &[("view Orders (2):", "view Orders (3):")],
                "the embedded element view Orders (3) has no place: add a line with [view: Orders",
            ),
            (
                &[("[view: Orders (2)]", "[view: Orders]")],
                "[view: Orders] is there twice",
            ),
            (
                &[("End\n", "[computed view: v2]\n")],
                "needs a section '---- computed view v2, value (formula) ----'",
            ),
            (
                &[("\n\"c\"\n", "\n\"c\" +\n")],
                "single category (formula): ",
            ),
            (
                &[("elements ----\nview", "elements ----\n    x: y\nview")],
                "'x: y' belongs to no embedded element",
            ),
        ] {
            let result = write(&raw, id, &with(&text, changes));
            let error = result.map(|_| expected).unwrap_err().to_string();
            assert!(error.contains(expected), "{error}\n{expected}");
        }
    }
}
