//! The buttons in the text of a form or page.

use nsf_core::{encode_lmbcs, ButtonLook, CodeLanguage, FontStyle, Locale, Result, Timedate};

use super::{compile_text, long, short, BEGIN, COLOR, END, HTML};
use crate::edit::refuse;
use crate::events::{event_records, NewEvent};
use crate::lotusscript::designer_source_of;
use crate::simple_actions;

pub(super) const BUTTON: u16 = 0xFFAB;
/// What each button has in front of its label.
pub(super) const HEAD: usize = 12;
pub(super) const BACKGROUND: u16 = 0x72;
pub(super) const PURPOSE: u16 = 0x62;
pub(super) const FORMULA_HOTSPOT: (u16, u16) = (0xFFA9, 0xAA);
const SCRIPT_HOTSPOT: (u16, u16) = (0xFFAD, 0xAE);
/// The kind of a hotspot that is a button.
const KIND: u16 = 3;
/// The records around a button, whether it has a formula or a script.
pub(super) const AROUND: (&[u8], &[u8]) = (&[0, 0, 0xAD, 0xFF], &[0, 0, 0xAE, 0]);
const HAS_FORMULA: u32 = 0x10;
const HAS_ACTIONS: u32 = 0x80;
const HAS_SCRIPT: u32 = 0x100;
const HAS_JAVASCRIPT: u32 = 0x20_0000;
const USUAL_FLAGS: u32 = 8;

const USUAL_FONT: &str = "sans-serif 10";

/// What is different in a button that stays.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ButtonChange {
    pub name: String,
    pub properties: ButtonProperties,
    /// A formula or simple actions for a button that has no code.
    pub click: Option<(CodeLanguage, String)>,
    /// JavaScript for a button that has no code.
    pub events: Vec<NewEvent>,
}

/// A button to add to a form or page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewButton {
    pub name: String,
    pub properties: ButtonProperties,
    /// A formula, simple actions or LotusScript.
    pub click: Option<(CodeLanguage, String)>,
    /// JavaScript instead of them.
    pub events: Vec<NewEvent>,
}

/// Properties of a button with their new values.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ButtonProperties {
    pub label: Option<String>,
    /// The width, the lines and the options, for [`ButtonLook::set_words`].
    pub words: Option<String>,
    /// The others. An empty value is the usual one.
    pub others: Vec<(String, String)>,
}

impl ButtonProperties {
    pub(super) fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// `face` returns the number of a typeface.
    pub(super) fn apply(
        &self,
        look: &mut ButtonLook,
        face: &mut dyn FnMut(&FontStyle) -> std::result::Result<u8, String>,
    ) -> std::result::Result<(), String> {
        if let Some(label) = &self.label {
            look.set_label(label)?;
        }
        if let Some(words) = &self.words {
            look.set_words(words)?;
        }
        for (key, value) in &self.others {
            match &key[..] {
                "font" => {
                    let value = if value.is_empty() { USUAL_FONT } else { value };
                    let font = FontStyle::parse(value)?;
                    look.set_font(&font, face(&font)?)?;
                }
                "background" => look.set_background(value)?,
                key => look.set_html(key, value)?,
            }
        }
        Ok(())
    }
}

/// The record that begins a button, with its code.
pub(super) fn hotspot(
    title: &str,
    name: &str,
    click: Option<(CodeLanguage, &str)>,
    locale: &Locale,
    changed: Timedate,
) -> Result<(Vec<u8>, u16)> {
    let fail = |detail: String| refuse(title, format!("button {name}: {detail}"));
    let (kinds, flags, code) = hotspot_code(click, locale, changed).map_err(fail)?;
    let size = u16::try_from(code.len()).map_err(|_| fail("its code is too long".into()))?;
    let body = [
        &KIND.to_le_bytes()[..],
        &(flags | USUAL_FLAGS).to_le_bytes(),
        &size.to_le_bytes(),
        &code,
    ];
    Ok((long(title, kinds.0, &body.concat())?, kinds.1))
}

/// The signatures of the records around it, its flags, and the code itself.
type HotspotCode = ((u16, u16), u32, Vec<u8>);

/// The records at the beginning and end of a button with this code, the flags for it, and the
/// code as it is stored.
pub(super) fn hotspot_code(
    click: Option<(CodeLanguage, &str)>,
    locale: &Locale,
    changed: Timedate,
) -> std::result::Result<HotspotCode, String> {
    Ok(match click {
        None => (FORMULA_HOTSPOT, 0, Vec::new()),
        // It is in the records that follow.
        Some((CodeLanguage::JavaScript, _)) => (SCRIPT_HOTSPOT, HAS_JAVASCRIPT, Vec::new()),
        Some((CodeLanguage::LotusScript, text)) => {
            let script = designer_source_of(text, Some("BUTTON"))?;
            let script = [&encode_lmbcs(&script)[..], &[0]].concat();
            (SCRIPT_HOTSPOT, HAS_SCRIPT, script)
        }
        Some((CodeLanguage::SimpleAction, text)) => {
            let actions = simple_actions::encode(&[], text, locale, changed)?;
            (SCRIPT_HOTSPOT, HAS_ACTIONS, actions)
        }
        Some((_, text)) => {
            let formula = compile_text(text, locale, changed)?;
            (FORMULA_HOTSPOT, HAS_FORMULA, formula)
        }
    })
}

/// The records behind that of a button, in the order in which Notes has them.
pub(super) fn parts(look: &ButtonLook) -> [(u16, &Vec<u8>); 4] {
    [
        (COLOR, &look.font_color),
        (BACKGROUND, &look.background),
        (PURPOSE, &look.purpose),
        (HTML, &look.html),
    ]
}

pub(super) fn record(title: &str, signature: u16, body: &[u8]) -> Result<Vec<u8>> {
    match (body.is_empty(), signature & 0xFF00) {
        (true, _) => Ok(Vec::new()),
        (_, 0) => Ok(short(signature, body)),
        _ => long(title, signature, body),
    }
}

impl NewButton {
    pub(super) fn records(
        &self,
        title: &str,
        faces: &mut dyn FnMut(&FontStyle) -> std::result::Result<u8, String>,
        locale: &Locale,
        changed: Timedate,
    ) -> Result<Vec<u8>> {
        let mut look = ButtonLook::new("");
        let applied = self.properties.apply(&mut look, faces);
        applied.map_err(|e| refuse(title, format!("button {}: {e}", self.name)))?;
        let click = match self.events.is_empty() {
            true => self.click.as_ref().map(|c| (c.0, &c.1[..])),
            false => Some((CodeLanguage::JavaScript, "")),
        };
        let [events, languages] = event_records(&self.events);
        let (begin, end) = hotspot(title, &self.name, click, locale, changed)?;
        let mut records = vec![begin, events, long(title, BUTTON, &look.button)?];
        for (signature, body) in parts(&look) {
            records.push(record(title, signature, body)?);
        }
        records.push(short(end, &[]));
        records.push(languages);
        records.insert(0, short(BEGIN, AROUND.0));
        records.push(short(END, AROUND.1));
        Ok(records.concat())
    }
}

#[cfg(test)]
mod tests {
    use crate::design_text_changes;
    use crate::form_lines::tests::{change, form, plain, source, FORM, TIME};
    use crate::{replace_design_codes, replace_element_file};
    use nsf_core::{Database, Result};

    const BUTTONS: &str = "
---- buttons ----
Save: at least 3cm wide, rounded, default
    font: Arial 9, bold, red
    background: #123456
    HTML class: big
Go:
    label: Los!
Empty: as wide as its label, no wrapping, cancel

---- button Save, click (formula) ----
@Command([FileSave])

---- button Go (LotusScript) ----
Sub Click(Source As Button)
\tMsgbox \"Hi\"
End Sub
";

    /// The form with three buttons.
    fn with_buttons() -> (Vec<u8>, u32, String) {
        let (raw, id) = form(b"C", &["B", "A"]);
        let edited = FORM.replace("Title\n", "Title [Save] and [Go]\n[Empty]\n");
        let new = change(&raw, id, &(edited + BUTTONS)).unwrap();
        let text = plain(&source(&new, id));
        (new, id, text)
    }

    fn edited(raw: &[u8], id: u32, text: &str, changes: &[(&str, &str)]) -> Result<String> {
        let mut new = text.to_owned();
        for (from, to) in changes {
            assert!(new.contains(from), "{from}\n{new}");
            new = new.replace(from, to);
        }
        let changed = change(raw, id, &new)?;
        Ok(plain(&source(&changed, id)))
    }

    #[test]
    fn buttons_are_added() {
        let (new, id, text) = with_buttons();
        let expected = [
            // The name of a button comes from its label.
            "\nTitle [Save] and [Los!]\n[Empty]\n[table t1]\n[subform: S]\n",
            "\n---- buttons ----\nSave: at least 3cm wide, rounded, default\n    font: Arial 9, \
             bold, red\n    background: #123456\n    HTML class: big\n\
             Los!: at most 5.08cm wide, 1 line\n\
             Empty: as wide as its label, no wrapping, cancel\n",
            "\n---- button Save, click (formula) ----\n@Command([FileSave])\n",
            "\n---- button Los! (LotusScript) ----\nPrivate Sub BindEvents(",
        ];
        for part in expected {
            assert!(text.contains(part), "{part}\n{text}");
        }
        let same = design_text_changes(&source(&new, id), None, &text).unwrap();
        assert!(same.is_empty());
    }

    #[test]
    fn a_script_gets_its_events() {
        let (new, id, _) = with_buttons();
        let source = source(&new, id);
        let db = Database::open(&new).unwrap();
        let note = db.enumerate_notes().unwrap().notes;
        let note = note.iter().find(|n| n.rrv_identifier == id).unwrap();
        let script = source.codes.iter().find(|c| c.place == "button Los!");
        let place = script.unwrap().location.unwrap();
        let items = db.note_items(note);
        let stored = &items[place.item].data()[place.start..][..place.len];
        let stored = String::from_utf8_lossy(stored);
        assert!(stored.contains("Sub BindEvents"), "{stored}");
    }

    #[test]
    fn buttons_are_changed_moved_and_removed() {
        let (new, id, text) = with_buttons();
        let edited = |changes: &[(&str, &str)]| edited(&new, id, &text, changes).unwrap();
        let changed = edited(&[
            (
                "Save: at least 3cm wide, rounded, default",
                "Save: 20 characters wide, square",
            ),
            ("    background: #123456\n", "    background: none\n"),
            ("    HTML class: big\n", ""),
            ("no wrapping, cancel", "OK"),
        ]);
        let look = "Save: 20 characters wide, square\n    font: Arial 9, bold, red\n    \
                    background: none\nLos!";
        assert!(changed.contains(look), "{changed}");
        assert!(!changed.contains("HTML"), "{changed}");

        // With its code, and into another line.
        let moved = edited(&[("Title [Save]", "Title"), ("[Empty]", "[Empty] [Save]")]);
        assert!(
            moved.contains("\nTitle and [Los!]\n[Empty] [Save]\n"),
            "{moved}"
        );
        assert!(moved.contains("---- button Save, click (formula) ----\n@Command([FileSave])"));

        let renamed = edited(&[
            ("[Save]", "[Store]"),
            ("\nSave:", "\nStore:"),
            ("button Save,", "button Store,"),
        ]);
        assert!(
            renamed.contains("\nTitle [Store] and [Los!]\n"),
            "{renamed}"
        );
        assert!(renamed.contains("\nStore: at least 3cm wide, rounded, default\n    font"));
        assert!(!renamed.contains("label:"), "{renamed}");

        let gone = "Empty: as wide as its label, no wrapping, cancel\n";
        let removed = edited(&[("[Empty]\n", ""), (gone, "")]);
        assert!(!removed.contains("Empty"), "{removed}");
    }

    /// A button without code gets some.
    #[test]
    fn buttons_get_a_formula() {
        let (new, id, text) = with_buttons();
        let code = "\n---- button Empty, click (formula) ----\n@Command([FileCloseWindow])\n";
        let edited = change(&new, id, &(text + code)).unwrap();
        let text = plain(&source(&edited, id));
        assert!(text.contains(code), "{text}");
    }

    #[test]
    fn buttons_with_javascript() {
        let (new, id, text) = with_buttons();
        let write = |raw: &[u8], id: u32, text: &str| {
            let db = Database::open(raw).unwrap();
            let locale = nsf_core::Locale::us();
            let new = replace_element_file(&db, id, 0, text.as_bytes(), &locale, TIME)?;
            Result::Ok(new.bytes.unwrap())
        };
        let long = "text('\u{e4}');\n".repeat(9_000) + "end();";
        let codes = [
            ("onClick (client)", "a();"),
            ("onClick", "b();\n\nc();"),
            ("onFocus", &long),
        ];
        let sections = codes
            .map(|(event, code)| format!("\n---- button Web, {event} (JavaScript) ----\n{code}\n"));
        let with_button = text
            .replace("[Empty]\n", "[Empty] [Web]\n")
            .replace("\nEmpty: ", "\nWeb: 3cm wide\nEmpty: ");
        let edited = write(&new, id, &(with_button.clone() + &sections.concat())).unwrap();
        let found = source(&edited, id);
        assert_eq!(found.codes.len(), source(&new, id).codes.len() + 3);
        for (event, code) in codes {
            let heading = format!("button Web, {event} (JavaScript)");
            let new = found.codes.iter().find(|c| c.heading() == heading);
            assert_eq!(new.map(|c| &c.source[..]), Some(code), "{heading}");
        }
        assert!(plain(&found).contains("\nWeb: 3cm wide\n"));

        // As Designer stores it.
        let db = Database::open(&edited).unwrap();
        let note = db.enumerate_notes().unwrap().notes;
        let note = note.iter().find(|n| n.rrv_identifier == id).unwrap();
        let data: Vec<u8> = db
            .note_items(note)
            .iter()
            .flat_map(|i| i.data().to_vec())
            .collect();
        let has = |part: &[u8]| data.windows(part.len()).any(|w| w == part);
        assert!(has(&[
            0xAD, 0xFF, 12, 0, 3, 0, 8, 0, 0x20, 0, 0, 0, 0x66, 0xFF, 32, 0, 0, 0, 0, 0, 1, 0, 4,
        ]));
        assert!(has(&[
            0xAE, 2, 0x5F, 0xFF, 16, 0, 1, 0, 0xD5, 0, 7, 0, 0, 0, 0, 0, 0, 0, 0x5F, 0xFF,
        ]));

        // It can get more, and be moved and removed.
        let text = found.text(None);
        let more = "\n---- button Web, onBlur (JavaScript) ----\nd();\n";
        let edited = write(&edited, id, &(text.clone() + more)).unwrap();
        let shown = source(&edited, id).text(None);
        assert!(shown.contains(more));
        let text = source(&edited, id).text(None);
        let moved = text.replace(" [Web]", "").replace("Title ", "Title [Web] ");
        let moved = write(&edited, id, &moved).unwrap();
        assert!(source(&moved, id).text(None).contains("Title [Web] [Save]"));
        assert!(source(&moved, id).text(None).contains(more));

        for (section, expected) in [
            ("button Web, onLoad (JavaScript)", "has no such event"),
            (
                "button Web, onFocus (client) (JavaScript)",
                "in the Notes client, but onClick",
            ),
            ("button Web, click (formula)", "can only have one"),
            ("button Web (LotusScript)", "can only have one"),
            (
                "button Save, onClick (JavaScript)",
                "only a button without code",
            ),
        ] {
            let text = format!("{with_button}{}\n---- {section} ----\n1\n", sections[0]);
            let error = write(&new, id, &text).map(|_| section).unwrap_err();
            assert!(error.to_string().contains(expected), "{section}: {error}");
        }
    }

    /// Those without code get some, and another end.
    #[test]
    fn empty_buttons_get_javascript() {
        let (new, id, text) = with_buttons();
        let codes = "\n---- button Empty, onClick (JavaScript) ----\na();\n\n\
                     ---- button Empty, onBlur (JavaScript) ----\nb();\n";
        let text = text.replace("cancel\n", "OK\n") + codes;
        let edited = change(&new, id, &text).unwrap();
        assert_eq!(plain(&source(&edited, id)), text);
        let both = text + "\n---- button Empty, click (formula) ----\n1\n";
        let error = change(&new, id, &both).map(|_| ()).unwrap_err();
        assert!(error.to_string().contains("can only have one"), "{error}");
    }

    #[test]
    fn codes_of_buttons_are_changed() {
        let (new, id, text) = with_buttons();
        let text = text
            .replace("\"Hi\"", "\"Ho\"")
            .replace("[FileSave]", "[FilePrint]");
        let changes = design_text_changes(&source(&new, id), None, &text).unwrap();
        assert_eq!(changes.codes.len(), 2);
        let db = Database::open(&new).unwrap();
        let locale = nsf_core::Locale::us();
        let edited = replace_design_codes(&db, &[(id, changes.codes)], &locale, TIME).unwrap();
        assert_eq!(plain(&source(&edited, id)), text);
    }

    #[test]
    fn other_changes_of_buttons_are_refused() {
        let (new, id, text) = with_buttons();
        for (from, to, expected) in [
            (
                "Save: at least 3cm wide",
                "Save: 3 parsecs wide",
                "is no width",
            ),
            ("rounded", "rounded, square", "does not fit the others"),
            ("rounded", "striped", "is not known for a button"),
            (
                "bold, red",
                "bold, system color",
                "cannot have the system color",
            ),
            ("#123456", "nocolor", "is no color"),
            ("    HTML class", "    HTML klass", "HTML klass"),
            ("[Save]", "[Save] [Save]", "is there twice"),
            ("[Save]", "[Store]", "[Store]"),
            ("Empty: as", "A: as", "A"),
        ] {
            let error = edited(&new, id, &text, &[(from, to)]);
            let error = error.map_err(|e| e.to_string()).unwrap_err();
            assert!(error.contains(expected), "{from} -> {to}: {error}");
        }
    }
}
