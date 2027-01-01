//! Tests for what a view points to: images, other views, and frames.

use nsf_core::{Database, Locale, Result, Timedate};

use super::{replace_view_formulas, ViewFormulas};
use crate::edit::find_note;
use crate::{create_database, create_design, NewDesign, NewKind};

const TIME: Timedate = Timedate {
    inner_0: 6_000_000,
    inner_1: 2_470_000,
};
const ONE: &str = "title: One\nalias: first\n\n---- view ----\nresponses in a hierarchy: no\n\
                   background: white\n\n---- columns ----\nselection:\n    SELECT @All\n\
                   column 1: A \"A\" (width 10, ascending)\ncolumn 2: B \"B\" (width 10)\n";

/// Like the text of [`ONE`], with more lines.
fn view(title: &str, options: &str, column: &str) -> String {
    let text = ONE.replace("title: One\nalias: first\n", &format!("title: {title}\n"));
    let text = text.replace(
        "background: white\n",
        &format!("background: white\n{options}"),
    );
    text.replace("ascending)\n", &format!("ascending)\n{column}"))
}

fn add(raw: &[u8], elements: &[(NewKind, &str)]) -> Result<(Vec<u8>, Vec<u32>)> {
    let new = elements.iter().map(|(kind, text)| NewDesign {
        kind: *kind,
        title: "x",
        contents: text.as_bytes(),
    });
    let new: Vec<_> = new.collect();
    create_design(&Database::open(raw).unwrap(), &new, &Locale::us(), TIME)
}

fn empty() -> Vec<u8> {
    create_database("Test", TIME).unwrap()
}

fn text(raw: &[u8], id: u32) -> String {
    let db = Database::open(raw).unwrap();
    let note = find_note(&db, id, "").unwrap();
    let source = db.design_source(&note).unwrap();
    source.text(db.view_design(&note).unwrap().as_ref())
}

fn edit(raw: &[u8], id: u32, old: &str, new: &str) -> Result<Vec<u8>> {
    let present = text(raw, id);
    assert!(present.contains(old), "{present}");
    let formulas = ViewFormulas::from_text(&present, &present.replacen(old, new, 1))?;
    let db = Database::open(raw).unwrap();
    replace_view_formulas(&db, &[(id, formulas)], &Locale::us(), TIME)
}

fn item(raw: &[u8], id: u32, name: &str) -> Option<Vec<u8>> {
    let db = Database::open(raw).unwrap();
    let note = find_note(&db, id, "").unwrap();
    let names = db.bucket_descriptor_block().unwrap().unwrap();
    let items = db.note_items(&note);
    let found = items.iter().find(|i| names.name(i.name_id) == Some(name));
    found.map(|i| i.data().to_vec())
}

const IMAGE: &str = "background image: \"a.gif\"\nbackground repeat: tiled\n";
const FORMULA: &str = "background image:\n    n := \"b.gif\";\n    n\n";

#[test]
fn backgrounds_and_frames_come_and_go() {
    let frame = "open in frame: \"Content\" in \"Main\"\n";
    let other = view("V", &format!("{IMAGE}{frame}"), "");
    let (raw, ids) = add(&empty(), &[(NewKind::View, ONE), (NewKind::Folder, &other)]).unwrap();
    assert!(text(&raw, ids[1]).contains(IMAGE));
    assert!(text(&raw, ids[1]).contains(frame));
    assert_eq!(text(&raw, ids[0]).matches("image").count(), 0);
    let format = |raw: &[u8], id: u32| item(raw, id, "$ViewFormat").unwrap();
    let plain = format(&raw, ids[0]);

    let usual = "background: white\n";
    let with = |lines: &str| format!("{usual}{lines}");
    let image = edit(&raw, ids[0], usual, &with(IMAGE)).unwrap();
    assert!(text(&image, ids[0]).contains(IMAGE));
    // As in a new view with the image.
    assert_eq!(format(&image, ids[0]), format(&raw, ids[1]));
    let computed = edit(&image, ids[0], IMAGE, FORMULA).unwrap();
    assert!(text(&computed, ids[0]).contains(FORMULA));
    // Without the line, the image is there once.
    assert!(!text(&computed, ids[0]).contains("repeat"));
    let none = edit(&computed, ids[0], FORMULA, "").unwrap();
    assert_eq!(format(&none, ids[0]), plain);

    let framed = edit(&raw, ids[0], usual, &with(frame)).unwrap();
    assert!(text(&framed, ids[0]).contains(frame));
    assert_eq!(
        item(&framed, ids[0], "$FrameInfo"),
        item(&raw, ids[1], "$FrameInfo")
    );
    let other = edit(&framed, ids[0], "\"Content\"", "\"Top\"").unwrap();
    assert!(text(&other, ids[0]).contains("\"Top\" in \"Main\""));
    let without = edit(&other, ids[0], "open in frame: \"Top\" in \"Main\"\n", "").unwrap();
    assert_eq!(item(&without, ids[0], "$FrameInfo"), None);

    for (lines, error) in [
        ("background repeat: tiled\n", "there is no image"),
        ("background image: a.gif\n", "between quotes"),
        ("background image:\n    \"a\" +\n", "background image"),
        ("background image: \"a\"\n    \"b\"\n", "not understood"),
        ("open in frame: \"Main\"\n", "a frame and its frameset"),
        ("grid:\n    1\n", "not understood"),
    ] {
        let result = edit(&raw, ids[0], usual, &with(lines));
        let message = result.unwrap_err().to_string();
        assert!(message.contains(error), "{lines}: {message}");
        let new = view("W", lines, "");
        let message = add(&raw, &[(NewKind::View, &new)]).unwrap_err().to_string();
        assert!(message.contains(error), "{lines}: {message}");
    }
}

#[test]
fn columns_have_images_and_formats_for_names() {
    let lines = [
        "  twistie image: \"a.gif\"\n",
        "  twistie image:\n    @If(1; \"a.gif\"; \"b.gif\")\n",
        "  names: a name\n",
        "  names: a name, online status, at the top\n",
        "  names: online status, name from B, or C\n",
    ];
    let (raw, ids) = add(&empty(), &[(NewKind::View, ONE)]).unwrap();
    let end = "ascending)\n";
    let plain = item(&raw, ids[0], "$ViewFormat");
    for line in lines {
        let changed = edit(&raw, ids[0], end, &format!("{end}{line}")).unwrap();
        assert!(text(&changed, ids[0]).contains(line), "{line}");
        let new = view("V", "", line);
        let (new, new_ids) = add(&raw, &[(NewKind::View, &new)]).unwrap();
        let format = |raw: &[u8], id: u32| item(raw, id, "$ViewFormat").unwrap();
        assert_eq!(format(&changed, ids[0]), format(&new, new_ids[0]), "{line}");
        let removed = edit(&changed, ids[0], line, "").unwrap();
        assert_eq!(item(&removed, ids[0], "$ViewFormat"), plain, "{line}");
    }
    // A formula that hides the column is in front of the image.
    let both = "  twistie image: \"a.gif\"\n  hidden when:\n    A = 1\n";
    let (new, new_ids) = add(&raw, &[(NewKind::View, &view("V", "", both))]).unwrap();
    assert!(text(&new, new_ids[0]).contains(both));
    let changed = edit(&new, new_ids[0], "a.gif", "longer.gif").unwrap();
    let changed = edit(&changed, new_ids[0], "A = 1", "A = 1 | B = 2").unwrap();
    let both = both.replace("a.gif", "longer.gif");
    let both = both.replace("A = 1", "A = 1 | B = 2");
    assert!(text(&changed, new_ids[0]).contains(&both));

    for (line, error) in [
        ("  names: at the top, at the bottom\n", "does not fit"),
        ("  names: a person\n", "not known"),
        ("  names: name from\n", "not known"),
        ("  twistie image: a.gif\n", "between quotes"),
        ("  twistie image:\n", "missing"),
        ("  twistie image:\n    \"a\" +\n", "twistie image"),
        ("  names: a name\n    A\n", "not understood"),
    ] {
        let result = edit(&raw, ids[0], end, &format!("{end}{line}"));
        let message = result.unwrap_err().to_string();
        assert!(message.contains(error), "{line}: {message}");
    }
}

#[test]
fn a_click_opens_another_view() {
    // Both are new and open each other.
    let one = view("One", "", "  click opens: Two\\More\n");
    let two = view("Two\\More", "", "  click opens: One\n");
    let elements = [(NewKind::View, &one[..]), (NewKind::Folder, &two)];
    let (raw, ids) = add(&empty(), &elements).unwrap();
    assert!(text(&raw, ids[0]).contains("  click opens: Two\\More\n"));
    assert!(text(&raw, ids[1]).contains("  click opens: One\n"));

    // By its alias or universal ID, or no longer.
    let (raw, third) = add(&raw, &[(NewKind::View, &ONE.replace("One", "Three"))]).unwrap();
    let line = "  click opens: Two\\More\n";
    let changed = edit(&raw, ids[0], line, "  click opens: first\n").unwrap();
    assert!(text(&changed, ids[0]).contains("  click opens: Three\n"));
    let db = Database::open(&raw).unwrap();
    let id = find_note(&db, third[0], "").unwrap().header.unid_hex();
    let same = edit(&raw, ids[0], line, &format!("  click opens: {id}\n")).unwrap();
    let format = |raw: &[u8]| item(raw, ids[0], "$ViewFormat").unwrap();
    assert_eq!(format(&same), format(&changed));
    let none = edit(&raw, ids[0], line, "").unwrap();
    assert_eq!(text(&none, ids[0]).matches("opens:").count(), 0);

    // A click can sort the view instead.
    let sorts = "ascending, click descending)\n";
    let sorted = edit(&raw, ids[0], &format!("ascending)\n{line}"), sorts).unwrap();
    assert!(item(&sorted, ids[0], "$Collation1").is_some());
    let back = edit(&sorted, ids[0], sorts, &format!("ascending)\n{line}")).unwrap();
    assert_eq!(format(&back), format(&raw));
    assert_eq!(item(&back, ids[0], "$Collation1"), None);

    for (new, error) in [
        (format!("{sorts}{line}"), "not both"),
        (
            "ascending)\n  click opens: Four\n".into(),
            "no view or folder 'Four'",
        ),
        ("ascending)\n  click opens:\n".into(), "missing"),
    ] {
        let result = edit(&raw, ids[0], &format!("ascending)\n{line}"), &new);
        let message = result.unwrap_err().to_string();
        assert!(message.contains(error), "{new}: {message}");
    }
    // A view that is gone has only its universal ID.
    let gone = crate::delete_design(&db, &[ids[1]], TIME).unwrap();
    let shown = text(&gone, ids[0]);
    let shown = shown
        .lines()
        .find_map(|l| l.strip_prefix("  click opens: "));
    assert_eq!(shown.map(str::len), Some(32));
    // The text with it can be edited.
    assert!(edit(&gone, ids[0], "width 10", "width 11").is_ok());
}

#[test]
fn shared_columns_give_their_links_to_views() {
    let shared = "title: S\n\n---- columns ----\ncolumn 1: A \"A\" (width 10, twistie)\n  \
                  names: a name\n  twistie image: \"a.gif\"\n  click opens: One\n";
    let copy = ONE.replace("title: One\nalias: first", "title: Two");
    let copy = copy.replace("A \"A\" (width 10, ascending)", "(shared column S)");
    let elements = [
        (NewKind::View, ONE),
        (NewKind::View, &copy[..]),
        (NewKind::SharedColumn, shared),
    ];
    let (raw, ids) = add(&empty(), &elements).unwrap();
    let lines = "  names: a name\n  twistie image: \"a.gif\"\n  click opens: One\n";
    assert!(text(&raw, ids[1]).contains(lines));
    // The whole text is the same as before for a new view.
    let whole = text(&raw, ids[1]).replace("title: Two", "title: Three");
    let (raw, more) = add(&raw, &[(NewKind::View, &whole)]).unwrap();
    assert_eq!(text(&raw, more[0]), whole);

    let changed = edit(&raw, ids[2], lines, "  click opens: Two\n").unwrap();
    for id in [ids[1], more[0]] {
        let text = text(&changed, id);
        assert!(text.contains("  click opens: Two\n") && !text.contains("twistie image"));
    }
    let message = edit(&raw, ids[1], "a.gif", "b.gif").unwrap_err();
    assert!(message.to_string().contains("shared column"));
}
