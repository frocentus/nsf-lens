//! Simple actions of actions, buttons and hotspots.

use nsf_core::{with_simple_actions, CodeLanguage, Locale, Timedate};

use crate::form_lines::compile_text;

type Outcome<T> = std::result::Result<T, String>;

/// How the heading of their section ends.
pub(crate) const ENDING: &str = " (simple actions)";
/// In place of the line in the whole text, which is not known here.
pub(crate) const OF_SECTION: &str = " of the section: ";

/// Takes the place of all formulas in a check.
const ANY_FORMULA: [u8; 2] = [0; 2];

/// The data with these simple actions. `old` is empty for new ones.
pub(crate) fn encode(
    old: &[u8],
    text: &str,
    locale: &Locale,
    changed: Timedate,
) -> Outcome<Vec<u8>> {
    with(old, text, &|formula| compile_text(formula, locale, changed))
}

/// Find mistakes in a section with simple actions. Formulas are not checked.
pub(crate) fn check(heading: &str, language: CodeLanguage, text: &str) -> Outcome<()> {
    if language == CodeLanguage::SimpleAction {
        with(&[], text, &|_| Ok(ANY_FORMULA.to_vec())).map_err(|e| format!("{heading}: {e}"))?;
    }
    Ok(())
}

/// The same with another way to make the formulas.
pub(crate) fn with(
    old: &[u8],
    text: &str,
    compile: &dyn Fn(&str) -> Outcome<Vec<u8>>,
) -> Outcome<Vec<u8>> {
    with_simple_actions(old, text, compile).map_err(|e| match e.split_once(": ") {
        Some((line, detail)) if line.starts_with("line ") => format!("{line}{OF_SECTION}{detail}"),
        _ => e,
    })
}

#[cfg(test)]
mod tests {
    use nsf_core::{Database, Locale, Result};

    use crate::form_lines::tests::{form, plain, source, FORM, TIME};
    use crate::{check_element_file, replace_element_file, TextProblem};

    const STEPS: &str = "\
mark document read
run formula
    FIELD A := \"x\";
    SELECT @All
send mail message
    to: \"Sales\"
    subject formula:
        \"Re: \" + Subject
    body:
        Hello,

        goodbye
";
    const LISTS: &str = "
---- buttons ----
Go: as wide as its label
Empty: as wide as its label

---- hotspots ----
h1: action, with a border

---- actions ----
action 1: \"Clean up\" (icon 5)
";

    fn change(raw: &[u8], id: u32, text: &str) -> Result<Vec<u8>> {
        let db = Database::open(raw).unwrap();
        let new = replace_element_file(&db, id, 0, text.as_bytes(), &Locale::us(), TIME)?;
        Ok(new.bytes.unwrap_or_else(|| raw.to_vec()))
    }

    fn section(place: &str, steps: &str) -> String {
        format!("\n---- {place}, click (simple actions) ----\n{steps}")
    }

    fn text() -> String {
        let text = FORM.replace(
            "Title\n",
            "Title [Go] [Empty]\n[hotspot h1]Here[end of h1]\n",
        );
        let hide = "\n---- action Clean up, hide when (formula) ----\n@IsNewDoc\n";
        let places = ["button Go", "hotspot h1", "action Clean up"];
        let codes = places.map(|p| section(p, STEPS)).concat();
        text + LISTS + &codes + hide
    }

    fn with_steps() -> (Vec<u8>, u32, String) {
        let (raw, id) = form(b"C", &["B", "A"]);
        let new = change(&raw, id, &text()).unwrap();
        let text = plain(&source(&new, id));
        (new, id, text)
    }

    #[test]
    fn simple_actions_are_added() {
        let (raw, id, text) = with_steps();
        for place in ["button Go", "hotspot h1", "action Clean up"] {
            assert!(text.contains(&section(place, STEPS)), "{place}\n{text}");
        }
        assert!(text.contains("\n---- action Clean up, hide when (formula) ----\n@IsNewDoc\n"));
        let source = source(&raw, id);
        assert!(source.problems.is_empty(), "{:?}", source.problems);
        assert_eq!(change(&raw, id, &source.text(None)).unwrap(), raw);

        // As Notes has them: the kind of the click, and the flags of the button and hotspot.
        let db = Database::open(&raw).unwrap();
        let notes = db.enumerate_notes().unwrap().notes;
        let note = notes.iter().find(|n| n.rrv_identifier == id).unwrap();
        let items = db.note_items(note);
        let records = items
            .iter()
            .flat_map(|i| nsf_core::walk_cd(i.data()).records);
        let mut found = Vec::new();
        for record in records.filter(|r| [0xFFAD, 0xFFBE, 0xFF5F].contains(&r.signature)) {
            found.push((record.signature, record.body[..4].to_vec()));
        }
        found.sort();
        let expected: [(u16, &[u8]); 4] = [
            (0xFF5F, &[1, 0, 0xD5, 0]),
            (0xFFAD, &[2, 0, 0x84, 0]),
            (0xFFAD, &[3, 0, 0x88, 0]),
            (0xFFBE, &[0, 0, 3, 0]),
        ];
        assert_eq!(found, expected.map(|(s, b)| (s, b.to_vec())));
    }

    #[test]
    fn simple_actions_change() {
        let (raw, id, text) = with_steps();
        // All of them at once, with more and with fewer bytes.
        for (from, to) in [
            ("to: \"Sales\"", "to: \"Sales and Marketing, Vienna\""),
            (
                "mark document read\n",
                "delete from database\nsend document\n",
            ),
            ("        \"Re: \" + Subject\n", "        Subject\n"),
        ] {
            let edited = text.replace(from, to);
            assert_eq!(edited.matches(to).count(), 3);
            let new = change(&raw, id, &edited).unwrap();
            assert_eq!(plain(&source(&new, id)), edited);
            let back = change(&new, id, &text).unwrap();
            assert_eq!(plain(&source(&back, id)), text);
        }
        // A button without code gets some.
        let more = section("button Empty", "send document\n");
        let new = change(&raw, id, &(text + &more)).unwrap();
        assert!(plain(&source(&new, id)).contains(&more));
    }

    #[test]
    fn mistakes_have_their_place() {
        let (raw, id, text) = with_steps();
        let db = Database::open(&raw).unwrap();
        let check = |text: &str| {
            let found = check_element_file(&db, id, 0, text, &Locale::us(), TIME).unwrap();
            let new = replace_element_file(&db, id, 0, text.as_bytes(), &Locale::us(), TIME);
            assert_eq!(found.is_empty(), new.is_ok(), "{found:?}\n{text}");
            let place = |p: &TextProblem| {
                let line = text.lines().nth(p.line).unwrap_or_default();
                (line.to_owned(), p.message.clone())
            };
            found.iter().map(place).collect::<Vec<_>>()
        };
        assert_eq!(check(&text), []);
        for (from, to, line, message) in [
            (
                "mark document read",
                "mark it read",
                "mark it read",
                "mark it read",
            ),
            (
                "    SELECT @All",
                "    SELECT @Al",
                "    SELECT @Al",
                "unknown function",
            ),
            (
                "    to: \"Sales\"",
                "    to: Sales",
                "    to: Sales",
                "between quotes",
            ),
        ] {
            for place in ["button Go", "hotspot h1", "action Clean up"] {
                let old = section(place, STEPS);
                let edited = text.replace(&old, &old.replace(from, to));
                let found = check(&edited);
                assert_eq!(found.len(), 1, "{found:?}");
                assert_eq!(found[0].0, line, "{found:?}");
                assert!(found[0].1.contains(message), "{found:?}");
            }
        }
        // In sections that are new as well.
        let more = section("button Empty", "send document\nmark it read\n");
        let found = check(&format!("{text}{more}"));
        assert_eq!(found[0].0, "mark it read", "{found:?}");
        // Only one kind of code.
        let more = "\n---- button Go, click (formula) ----\n@True\n";
        assert!(check(&format!("{text}{more}"))[0]
            .1
            .contains("cannot be added"));
    }
}
