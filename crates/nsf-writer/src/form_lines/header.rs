//! The header area of forms, which stays at its place when people scroll. In the text, a
//! line ends it; in the data, records are around it and around the rest of the form.

use nsf_core::{
    walk_cd, Database, DesignKind, DesignSource, FormOptions, Result, HEADER_END, TABLE_END,
};

use super::tables::TABLE_ENDS;
use super::{long, short, HEADER_BEGIN, HEADER_FINISH, PARAGRAPH, STYLE};
use crate::edit::refuse;
use crate::form_options::NewOptions;

type Outcome<T> = std::result::Result<T, String>;

/// Where the header area of a form ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HeaderEnd {
    /// It stays between the same paragraphs, or there is none.
    #[default]
    Unchanged,
    /// The form has none anymore. Its lines stay.
    Removed,
    /// Behind this number of lines of the new text, not counting empty ones.
    After(usize),
}

fn is_filled(line: &&str) -> bool {
    !line.trim().is_empty()
}

fn filled(text: &str, lines: usize) -> usize {
    text.lines().take(lines).filter(is_filled).count()
}

/// Takes the line that ends the header area out of the section `text`. Returns the rest, and
/// how many lines are in front of it, not counting empty ones.
pub(crate) fn take_header(source: &DesignSource, edited: &str) -> Outcome<(String, Option<usize>)> {
    let nothing = || Ok((edited.to_owned(), None));
    let is_end = |line: &str| line.trim() == HEADER_END;
    if source.text.contains(HEADER_END) {
        // It is a text of the form that only looks like it.
        return nothing();
    }
    let is_heading = |line: &str| line.starts_with("---- ") && line.trim_end().ends_with(" ----");
    let (mut is_text, mut tables, mut lines) = (false, 0_usize, 0);
    let (mut rest, mut found) = (String::new(), None);
    for line in edited.split_inclusive('\n') {
        if is_heading(line) {
            is_text = line.trim_end() == "---- text ----";
        } else if is_text && is_end(line) {
            if source.kind != DesignKind::Form {
                return Err(format!("'{HEADER_END}': only forms have a header area"));
            }
            if tables > 0 {
                return Err(format!("the line '{HEADER_END}' cannot be in a table"));
            }
            if found.replace(lines).is_some() {
                return Err(format!("the line '{HEADER_END}' is there twice"));
            }
            continue;
        } else if is_text && line.contains(HEADER_END) {
            return Err(format!("'{HEADER_END}' has to be alone in its line"));
        } else if is_text {
            lines += usize::from(is_filled(&line));
            tables += usize::from(super::begins_table(line));
            tables = tables.saturating_sub(usize::from(line.trim() == TABLE_END));
        }
        rest += line;
    }
    match found {
        Some(0) if source.header_lines.is_none() => Err(format!(
            "the header area is empty: a line has to be in front of '{HEADER_END}'"
        )),
        _ => Ok((rest, found)),
    }
}

/// What the text says about the look of the header area, or an inner `None` without such a line.
/// It is `None` if the text has no properties of the form, which then stay.
pub(crate) fn header_look(source: &DesignSource, text: &str) -> Option<Option<String>> {
    let heading = format!("---- {} ----", source.options.as_ref()?.heading());
    let mut lines = text.lines().skip_while(|l| l.trim_end() != heading);
    let lines = lines.next().map(|_| lines)?;
    let mut lines = lines.take_while(|l| !l.starts_with("---- "));
    let look = lines.find_map(|l| l.split_once(':').filter(|l| l.0.trim() == HEADER));
    Some(look.map(|look| look.1.trim().to_owned()))
}

const HEADER: &str = FormOptions::HEADER;
const NO_HEADER: &str = FormOptions::NO_HEADER;

/// Whether the look of the header area and the line that ends it fit together. A new one
/// without a look gets the usual one.
pub(crate) fn check_header(
    source: &DesignSource,
    options: &mut NewOptions,
    look: Option<Option<String>>,
    end: Option<usize>,
) -> Outcome<HeaderEnd> {
    let before = source.options.as_ref().and_then(|o| o.get(HEADER));
    let before = before.filter(|look| look != NO_HEADER);
    let is_kept = look.is_none() && source.header_lines.is_some();
    let look = look.flatten();
    match (end, look.as_deref()) {
        (Some(_), None) if source.options.is_none() && !is_kept => {
            Err("this form has no properties that can be changed".to_owned())
        }
        (Some(_), Some(NO_HEADER)) => Err(format!(
            "'{HEADER}: {NO_HEADER}' does not fit the line '{HEADER_END}' in the section 'text'"
        )),
        (Some(end), look) => {
            if look.is_none() && !is_kept {
                let usual = FormOptions::NEW_HEADER;
                options.retain(|o| o.0 != HEADER);
                if before.as_deref() != Some(usual) {
                    options.push((HEADER.to_owned(), usual.to_owned()));
                }
            }
            Ok(HeaderEnd::After(end))
        }
        (None, Some(look)) if look != NO_HEADER => Err(format!(
            "'{HEADER}: {look}' needs the line '{HEADER_END}' in the section 'text', behind the \
             last line of the header area"
        )),
        (None, None) if source.header_lines.is_some() => Err(format!(
            "the line '{HEADER_END}' is missing in the section 'text'; the line \
             '{HEADER}: {NO_HEADER}' in the section 'form' removes the header area"
        )),
        _ if source.header_lines.is_some() => Ok(HeaderEnd::Removed),
        _ => Ok(HeaderEnd::Unchanged),
    }
}

/// Whether the header area of the present text ends behind this number of lines.
pub(crate) fn is_same_end(source: &DesignSource, end: HeaderEnd) -> bool {
    let present = source.header_lines.map(|n| filled(&source.text, n));
    match end {
        HeaderEnd::Unchanged => true,
        HeaderEnd::Removed => present.is_none(),
        HeaderEnd::After(lines) => present == Some(lines),
    }
}

type Bodies = Vec<(usize, Vec<u8>)>;

fn source_of(bodies: &Bodies) -> DesignSource {
    let bodies: Vec<&[u8]> = bodies.iter().map(|b| &b.1[..]).collect();
    DesignSource::of_form(&bodies)
}

/// The records around the areas with their items and places, in their order.
fn regions(bodies: &Bodies) -> Vec<(u16, usize, usize, usize)> {
    let mut out = Vec::new();
    for (i, (_, data)) in bodies.iter().enumerate() {
        for record in walk_cd(data).records {
            if [HEADER_BEGIN, HEADER_FINISH].contains(&record.signature) {
                let start = record.bytes.as_ptr() as usize - data.as_ptr() as usize;
                out.push((record.signature, i, start, record.bytes.len()));
            }
        }
    }
    out
}

/// Whether the areas follow each other, and nothing is behind the last one.
fn is_in_order(bodies: &Bodies, regions: &[(u16, usize, usize, usize)]) -> bool {
    let [first, end, next, last] = regions else {
        return false;
    };
    let signatures = [first.0, end.0, next.0, last.0];
    let size = |i: usize| bodies.get(i).map_or(0, |b| b.1.len());
    let follows = |a: &(u16, usize, usize, usize), item: usize, start: usize| {
        a.1 == item && a.2 + a.3 == start || a.2 + a.3 == size(a.1) && a.1 + 1 == item && start == 0
    };
    signatures == [HEADER_BEGIN, HEADER_FINISH, HEADER_BEGIN, HEADER_FINISH]
        && follows(end, next.1, next.2)
        && (last.1, last.2 + last.3) == (bodies.len() - 1, size(bodies.len() - 1))
}

/// Puts the end of the header area where the new text has it.
pub(super) fn place_header(title: &str, mut bodies: Bodies, end: HeaderEnd) -> Result<Bodies> {
    let lines = match end {
        HeaderEnd::Unchanged => return Ok(bodies),
        HeaderEnd::Removed => None,
        HeaderEnd::After(lines) => Some(lines),
    };
    let old = regions(&bodies);
    if let Some(lines) = lines.filter(|_| is_in_order(&bodies, &old)) {
        let present = source_of(&bodies);
        if present.header_lines.map(|n| filled(&present.text, n)) == Some(lines) {
            return Ok(bodies);
        }
    }
    for (_, item, start, len) in old.into_iter().rev() {
        bodies[item].1.drain(start..start + len);
    }
    for (_, data) in &mut bodies {
        // The last record may not be filled up.
        data.resize(data.len().next_multiple_of(2), 0);
    }
    let Some(lines) = lines else {
        return Ok(bodies);
    };
    let fail = |detail: String| Err(refuse(title, detail));

    let source = source_of(&bodies);
    let texts = || source.text.lines().filter(is_filled);
    let places = source.places.iter().filter(|p| !p.is_in_section);
    let places = { places }.filter(|p| filled(&source.text, p.lines) == lines);
    let mut places = places.map(|p| (p.item, p.start.next_multiple_of(2)));
    let Some(mut place) = places.next().filter(|_| lines > 0) else {
        let last = texts().nth(lines.saturating_sub(1)).unwrap_or_default();
        return fail(format!(
            "the header area cannot end behind the line '{last}': the next line belongs to the \
             same paragraph, or it is in a section or hotspot"
        ));
    };
    let paragraph = |style: &[u8]| [short(PARAGRAPH, &[]), short(STYLE, style)].concat();
    let style_before = |item: usize, start: usize| -> Option<Vec<u8>> {
        let before = bodies[..item].iter().map(|b| &b.1[..]);
        let before = before.chain([&bodies[item].1[..start]]);
        let mut styles = before.flat_map(|data| walk_cd(data).records);
        let mut found = None;
        for record in styles.by_ref().filter(|r| r.signature == STYLE) {
            found = Some(record.body.to_vec());
        }
        found
    };
    let ends_with_table = |item: usize, start: usize| {
        let records = walk_cd(&bodies[item].1[..start]).records;
        records
            .last()
            .is_some_and(|r| TABLE_ENDS.contains(&r.signature))
    };
    let Some(style) = style_before(place.0, place.1) else {
        return fail("the header area has no paragraph".to_owned());
    };
    // A table has to have a paragraph behind it.
    let mut before = Vec::new();
    if ends_with_table(place.0, place.1) {
        match places.next() {
            Some(next) => place = next,
            None => before = paragraph(&style),
        }
    }
    let begin = |area: u8| {
        let body = [&[1, 0, 0, 0, area, 0][..], &[0; 36]].concat();
        long(title, HEADER_BEGIN, &body)
    };
    let finish = |area: u8| long(title, HEADER_FINISH, &[&[area, 0][..], &[0; 36]].concat());
    let last = bodies.len() - 1;
    let is_end = place == (last, bodies[last].1.len());
    let mut middle = [before, finish(1)?, begin(2)?].concat();
    if is_end {
        // The rest of the form also needs a paragraph.
        middle.extend(paragraph(&style));
    }
    let end = &mut bodies[last].1;
    end.extend(finish(2)?);
    bodies[place.0].1.splice(place.1..place.1, middle);
    let first = bodies.iter().enumerate().find_map(|(i, (_, data))| {
        let records = walk_cd(data).records;
        let paragraph = records.iter().find(|r| r.signature == PARAGRAPH)?;
        Some((
            i,
            paragraph.bytes.as_ptr() as usize - data.as_ptr() as usize,
        ))
    });
    let Some((item, start)) = first else {
        return fail("the header area has no paragraph".to_owned());
    };
    bodies[item].1.splice(start..start, begin(1)?);
    Ok(bodies)
}

/// How many paragraphs are in the header area, as Notes counts them: a table is one, and a
/// subform as many as it has. It is 0 without a header area.
pub(super) fn header_size(db: &Database, bodies: &[&[u8]]) -> usize {
    let mut nesting = nsf_core::CdNesting::default();
    let mut size = 0;
    let mut is_over = false;
    for data in bodies {
        for record in walk_cd(data).records {
            nesting.read(&record);
            is_over |= record.signature == HEADER_FINISH;
            size += usize::from(!is_over && record.signature == PARAGRAPH && nesting.is_outside());
        }
    }
    if !is_over {
        return 0;
    }
    let source = DesignSource::of_form(bodies);
    let lines = source.header_lines.unwrap_or_default();
    let subforms = source.text.lines().take(lines).filter_map(|line| {
        let name = line.trim().strip_prefix("[subform: ")?;
        name.strip_suffix(']')
    });
    size + subforms
        .filter_map(|name| paragraphs_of_subform(db, name))
        .map(|paragraphs| paragraphs.saturating_sub(1))
        .sum::<usize>()
}

/// The number of paragraphs of a subform in this database.
fn paragraphs_of_subform(db: &Database, name: &str) -> Option<usize> {
    let notes = db.enumerate_notes().ok()?.notes;
    let mut found = notes.iter().filter(|n| {
        !n.in_trash
            && !n.header.is_likely_deletion_stub()
            && n.header.note_class.0 & 0x7FFF == nsf_core::NoteClass::FORM
    });
    let note = found.find(|note| {
        let source = db.design_source(note);
        let source = source.filter(|s| s.kind == DesignKind::Subform);
        source.is_some_and(|s| {
            let mut names = std::iter::once(&s.title).chain(&s.aliases);
            names.any(|n| n.eq_ignore_ascii_case(name))
        })
    })?;
    let names = db.bucket_descriptor_block().ok()??;
    let mut nesting = nsf_core::CdNesting::default();
    let mut size = 0;
    for item in db.note_items(note) {
        if names
            .name(item.name_id)
            .is_some_and(|n| n.eq_ignore_ascii_case("$Body"))
        {
            for record in walk_cd(item.data()).records {
                nesting.read(&record);
                size += usize::from(record.signature == PARAGRAPH && nesting.is_outside());
            }
        }
    }
    Some(size)
}

#[cfg(test)]
mod tests {
    use nsf_core::{Database, Locale};

    use super::super::tests::{form, source, TIME};
    use super::*;
    use crate::edit::find_note;
    use crate::replace_element_file;

    const USUAL: &str = "header area: 100px high, no scroll bars, 3D border\n";

    fn write(raw: &[u8], id: u32, text: &str) -> Result<Vec<u8>> {
        let db = Database::open(raw).unwrap();
        let new = replace_element_file(&db, id, 0, text.as_bytes(), &Locale::us(), TIME)?;
        Ok(new.bytes.unwrap_or_else(|| raw.to_vec()))
    }

    fn text(raw: &[u8], id: u32) -> String {
        source(raw, id).text(None)
    }

    /// The items for the header area, and the signatures of the records in the body.
    fn stored(raw: &[u8], id: u32) -> (Option<f64>, bool, Vec<u16>) {
        let db = Database::open(raw).unwrap();
        let note = find_note(&db, id, "").unwrap();
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let items = db.note_items(&note);
        let named = |name: &str| {
            let mut items = items.iter();
            items.find(|i| names.name(i.name_id) == Some(name))
        };
        let count = named("$HeaderArea").map(|i| i.data().try_into().unwrap());
        let body = named("$Body").unwrap().data();
        (
            count.map(f64::from_le_bytes),
            named("$RegionFrameset").is_some(),
            walk_cd(body).records.iter().map(|r| r.signature).collect(),
        )
    }

    #[test]
    fn header_areas_are_added_moved_and_removed() {
        let (raw, id) = form(b"C", &["B", "A"]);
        let before = text(&raw, id);
        assert!(!before.contains("header area"));
        let own = stored(&raw, id);
        assert_eq!((own.0, own.1), (None, false));

        // Behind a line, and with everything in front of it.
        let end = |behind: &str| {
            let line = format!("{behind}\n");
            assert_eq!(before.matches(&line).count(), 1, "{before}");
            before.replace(&line, &format!("{line}{HEADER_END}\n"))
        };
        let added = write(&raw, id, &end("Title")).unwrap();
        let expected =
            |text: &str| text.replace("\n\n---- styles", &format!("\n{USUAL}\n---- styles"));
        assert_eq!(text(&added, id), expected(&end("Title")));
        let new = stored(&added, id);
        assert_eq!((new.0, new.1), (Some(1.0), true));
        let regions = |all: &[u16]| {
            let around = |s: &&u16| [HEADER_BEGIN, HEADER_FINISH].contains(s);
            all.iter().filter(around).count()
        };
        assert_eq!((regions(&new.2), new.2.len()), (4, own.2.len() + 4));
        assert_eq!(
            (new.2[0], new.2.last()),
            (HEADER_BEGIN, Some(&HEADER_FINISH))
        );

        // Behind a table, there has to be a paragraph.
        let moved = write(&added, id, &expected(&end(TABLE_END))).unwrap();
        assert_eq!(text(&moved, id), expected(&end(TABLE_END)));
        assert_eq!(regions(&stored(&moved, id).2), 4);

        // Together with new lines around the end.
        let edited = expected(&end("Title")).replace(
            &format!("{HEADER_END}\n"),
            &format!("In the header\n{HEADER_END}\nBelow\n"),
        );
        let both = write(&moved, id, &edited).unwrap();
        assert_eq!(text(&both, id), edited);
        assert_eq!(stored(&both, id).0, Some(2.0));

        // Without it, all lines stay.
        let none = "header area: none\n";
        let removed = write(
            &added,
            id,
            &before.replace("\n\n---- styles", &format!("\n{none}\n---- styles")),
        );
        let removed = removed.unwrap();
        assert_eq!(text(&removed, id), before);
        assert_eq!(stored(&removed, id), own);
    }

    #[test]
    fn the_look_of_header_areas_changes() {
        let (raw, id) = form(b"C", &["B", "A"]);
        let edited = text(&raw, id).replace("Title\n", &format!("Title\n{HEADER_END}\n"));
        let raw = write(&raw, id, &edited).unwrap();
        for look in [
            "as high as its contents, scroll bars, border 2px, border color red",
            "30% high, fixed size, border 1px, 3D border",
        ] {
            let edited = text(&raw, id).replace(USUAL, &format!("header area: {look}\n"));
            let new = write(&raw, id, &edited).unwrap();
            assert_eq!(text(&new, id), edited);
        }
        // Without the line, it is as usual, and so it is without all properties.
        let edited = text(&raw, id).replace(USUAL, "");
        assert_eq!(text(&write(&raw, id, &edited).unwrap(), id), text(&raw, id));
    }

    #[test]
    fn mistakes_are_refused() {
        let (raw, id) = form(b"C", &["B", "A"]);
        let before = text(&raw, id);
        let line = format!("Title\n{HEADER_END}\n");
        let with = before.replace("Title\n", &line);
        let added = write(&raw, id, &with).unwrap();
        let own = text(&added, id);
        let fails = |raw: &[u8], text: &str, expected: &str| {
            let error = write(raw, id, text).unwrap_err().to_string();
            assert!(error.contains(expected), "{error}");
        };
        fails(&added, &before, "is missing in the section 'text'");
        fails(
            &added,
            &own.replace(USUAL, "header area: none\n"),
            "does not fit",
        );
        fails(
            &added,
            &own.replace(USUAL, "header area: 5cm high\n"),
            "no height",
        );
        fails(
            &raw,
            &before.replace("\n\n---- styles", &format!("\n{USUAL}\n---- styles")),
            "needs the line",
        );
        fails(
            &raw,
            &with.replace("{f1}Title\n", ""),
            "a line has to be in front",
        );
        fails(&raw, &with.replace("Title\n", ""), "alone in its line");
        fails(
            &raw,
            &before.replace("|| ", &format!("{HEADER_END}\n|| ")),
            "in a table",
        );
        let twice = with.replace(TABLE_END, &format!("{TABLE_END}\n{HEADER_END}"));
        fails(&raw, &twice, "is there twice");
    }
}
