//! The section `calendar` of a view that shows its documents in a calendar.

use nsf_core::{Calendar, FontStyle, ViewOptions, DEFAULT_STYLE};

use super::columns::FLAGS;
use super::looks::Styles;
use super::{CalendarChange, Format, Part, Place};
use crate::edit::u16_of;

/// The line above the properties.
pub(super) const HEADING: &str = "---- calendar ----";
pub(super) const ITEM: &str = "$CalendarFormat";
pub(super) const TYPE: u16 = 0x0018;
const SORTED: usize = 0x0001;

/// The lines of the section.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct CalendarLines {
    is_given: bool,
    /// All properties, also those that are not named.
    options: Vec<(String, String)>,
    /// The names of the fonts, and the line that has them.
    fonts: [Option<(String, usize)>; 4],
}

impl CalendarLines {
    /// Takes the lines of the section out of the others.
    pub(super) fn take(parts: &mut Vec<&Part>) -> Result<Self, String> {
        let mut out = Self {
            is_given: parts.iter().any(|p| p.line == HEADING),
            ..Self::default()
        };
        if !out.is_given {
            return Ok(out);
        }
        let mut given: Vec<(&str, &str)> = Vec::new();
        let mut plain = Calendar::default();
        for part in parts.iter().filter(|p| p.place == Some(Place::Calendar)) {
            let fail = |detail: String| Err(format!("line {}: {detail}", part.number));
            if !part.text.is_empty() {
                return fail("the lines below are not understood".into());
            }
            let Some((name, value)) = part.line.split_once(':') else {
                return fail("a property is a name and a value, as in 'today: red'".into());
            };
            let (name, value) = (name.trim(), value.trim());
            if let Some(font) = Calendar::FONTS.iter().position(|f| *f == name) {
                if !nsf_core::is_style_name(value) {
                    return fail(format!("'{value}' is not the name of a font"));
                }
                if out.fonts[font].is_some() {
                    return fail(format!("'{name}' is given twice"));
                }
                out.fonts[font] = Some((value.to_owned(), part.number));
                continue;
            }
            if given.iter().any(|g| g.0 == name) {
                return fail(format!("'{name}' is given twice"));
            }
            // Values that are not understood can only stay.
            if value != ViewOptions::UNKNOWN {
                if let Err(detail) = plain.set(name, value) {
                    return fail(detail);
                }
            }
            given.push((name, value));
        }
        let all = Calendar::defaults().map(|(name, usual)| {
            let found = given.iter().find(|g| g.0 == name);
            (name.to_owned(), found.map_or(usual, |g| g.1).to_owned())
        });
        out.options = all.collect();
        parts.retain(|p| p.place != Some(Place::Calendar) && p.line != HEADING);
        Ok(out)
    }

    /// The names of the fonts of all parts, if this is a calendar.
    pub(super) fn font_names(&self) -> Vec<String> {
        let name = |font: &Option<(String, usize)>| match font {
            Some((name, _)) => name.clone(),
            None => DEFAULT_STYLE.to_owned(),
        };
        match self.is_given {
            true => self.fonts.iter().map(name).collect(),
            false => Vec::new(),
        }
    }

    fn fonts_of(&self, styles: &Styles) -> Result<[Option<FontStyle>; 4], String> {
        let mut out = [None, None, None, None];
        for (place, font) in out.iter_mut().zip(&self.fonts) {
            *place = match font {
                None => styles.font(DEFAULT_STYLE).cloned(),
                Some((name, number)) => match styles.font(name) {
                    Some(font) => Some(font.clone()),
                    None => {
                        return Err(format!(
                            "line {number}: there is no font '{name}' in the section 'styles'"
                        ))
                    }
                },
            };
        }
        Ok(out)
    }

    /// Everything about a calendar that the view does not have yet.
    pub(super) fn as_new(&self, styles: &Styles) -> Result<Option<CalendarChange>, String> {
        if !self.is_given {
            return Ok(None);
        }
        let fonts = self.fonts_of(styles)?.into_iter().enumerate();
        Ok(Some(CalendarChange::New {
            options: self.options.clone(),
            fonts: fonts.filter_map(|(i, f)| Some((i, f?))).collect(),
        }))
    }

    /// What changes from these lines to the new ones.
    pub(super) fn changes(
        &self,
        styles: &Styles,
        new: &Self,
        new_styles: &Styles,
    ) -> Result<Option<CalendarChange>, String> {
        match (self.is_given, new.is_given) {
            (false, _) => return new.as_new(new_styles),
            (true, false) => return Ok(Some(CalendarChange::Removed)),
            _ => {}
        }
        let options = self.options.iter().zip(&new.options);
        let options = options.filter(|(old, new)| old != new);
        let options: Vec<_> = options.map(|(_, new)| new.clone()).collect();
        let old = self.fonts_of(styles)?;
        let fonts = new.fonts_of(new_styles)?.into_iter().zip(old).enumerate();
        let fonts = fonts.filter(|(_, (new, old))| new != old);
        let fonts: Vec<_> = fonts.filter_map(|(i, (new, _))| Some((i, new?))).collect();
        let is_same = options.is_empty() && fonts.is_empty();
        Ok((!is_same).then_some(CalendarChange::Changed { options, fonts }))
    }
}

impl CalendarChange {
    /// The calendar with its new properties. `present` is the one the view has, or had
    /// before it was a list.
    pub(super) fn apply(
        &self,
        present: Option<&[u8]>,
        options: &mut ViewOptions,
        format: &mut Format,
    ) -> Result<Option<Vec<u8>>, String> {
        let stored = present.map(|data| Calendar {
            format: data.to_vec(),
            headings: options.calendar_headings(),
        });
        let (mut calendar, given, fonts) = match self {
            Self::Removed => {
                options.set_calendar(false);
                return Ok(None);
            }
            Self::New { options, fonts } => {
                let stored = stored.filter(Calendar::is_complete);
                (stored.unwrap_or_default(), options, fonts)
            }
            Self::Changed { options, fonts } => {
                let stored = stored.ok_or("the calendar has no properties")?;
                (stored, options, fonts)
            }
        };
        if matches!(self, Self::New { .. }) {
            // Notes takes the time from the first column, and the length from the second.
            let is_sorted = |c: &super::Column| u16_of(&c.data, FLAGS) & SORTED != 0;
            if format.columns.len() < 2 || !format.columns.first().is_some_and(is_sorted) {
                return Err(
                    "a calendar needs a first column that is sorted and has the date and \
                     time, and a second one with the length in minutes"
                        .into(),
                );
            }
            calendar.headings = options.calendar_headings();
            options.set_calendar(true);
        }
        for (name, value) in given {
            let result = calendar.set(name, value);
            result.map_err(|detail| format!("{name}: {detail}"))?;
        }
        for (index, font) in fonts {
            let face = format.face_with(font, &calendar.faces())?;
            let result = calendar.set_font(*index, face, font);
            result.map_err(|detail| format!("{}: {detail}", Calendar::FONTS[*index]))?;
        }
        options.set_calendar_headings(calendar.headings);
        Ok(Some(calendar.format))
    }
}

#[cfg(test)]
mod tests {
    use nsf_core::{Database, Locale, Timedate};

    use crate::{
        create_database, create_design, replace_view_formulas, NewDesign, NewKind, ViewFormulas,
    };

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };
    const COLUMNS: &str = "---- columns ----\nselection:\n    SELECT @All\n\
                           column 1: Start \"Start\" (width 10, ascending)\n\
                           column 2: Length \"Length\" (width 10)\n";
    const CALENDAR: &str = "---- calendar ----\nformats: one day, one month\ntoday: blue\n\
                            heading font: big\n\n---- styles ----\n\
                            font default: sans-serif 10\nfont titles: sans-serif 9\n\
                            font big: Verdana 14, bold\n\n";

    fn create(kind: NewKind, contents: &str) -> nsf_core::Result<(Vec<u8>, u32)> {
        let raw = create_database("Test", TIME)?;
        let element = NewDesign {
            kind,
            title: "V",
            contents: contents.as_bytes(),
        };
        let db = Database::open(&raw)?;
        let (raw, ids) = create_design(&db, &[element], &Locale::us(), TIME)?;
        Ok((raw, ids[0]))
    }

    fn text(raw: &[u8], id: u32) -> String {
        let db = Database::open(raw).unwrap();
        let note = crate::edit::find_note(&db, id, "").unwrap();
        let design = db.view_design(&note).unwrap();
        db.design_source(&note).unwrap().text(design.as_ref())
    }

    fn change(raw: &[u8], id: u32, from: &str, to: &str) -> Result<Vec<u8>, String> {
        let old = text(raw, id);
        assert!(old.contains(from), "{from} in {old}");
        let new = ViewFormulas::from_text(&old, &old.replacen(from, to, 1));
        let new = new.map_err(|e| e.to_string())?;
        let db = Database::open(raw).unwrap();
        replace_view_formulas(&db, &[(id, new)], &Locale::us(), TIME).map_err(|e| e.to_string())
    }

    fn section(text: &str) -> &str {
        let start = text.find("---- calendar ----").unwrap();
        text[start..].split("\n\n").next().unwrap()
    }

    #[test]
    fn new_views_can_be_calendars() {
        let (raw, id) = create(NewKind::View, &format!("{CALENDAR}{COLUMNS}")).unwrap();
        let made = text(&raw, id);
        for line in [
            "formats: one day, one month",
            "headings: tabs",
            "today: blue",
            "other months text: gray",
            "heading font: big",
        ] {
            assert!(
                section(&made).lines().any(|l| l == line),
                "{line} in {made}"
            );
        }
        assert!(made.contains("\nfont big: Verdana 14, bold\n"));
        assert!(!made.contains("headings: beveled"));

        let calendar = format!("{CALENDAR}{COLUMNS}");
        let folder = create(
            NewKind::Folder,
            &calendar.replace("selection:\n    SELECT @All\n", ""),
        );
        assert!(folder.unwrap_err().to_string().contains("not folders"));
        let unsorted = create(NewKind::View, &calendar.replace(", ascending", ""));
        assert!(unsorted.unwrap_err().to_string().contains("sorted"));
        let font = create(
            NewKind::View,
            &calendar.replace("heading font: big", "day font: x"),
        );
        assert!(font.unwrap_err().to_string().contains("no font 'x'"));
    }

    #[test]
    fn lists_become_calendars_and_lists_again() {
        let (raw, id) = create(NewKind::View, COLUMNS).unwrap();
        let list = text(&raw, id);
        assert!(!list.contains("---- calendar"));
        let added = CALENDAR.replace("---- styles ----\nfont default: sans-serif 10\n", "");
        let (calendar, font) = added.split_once("\n\n").unwrap();
        let start = list.find("---- styles ----\n").unwrap();
        let end = start + "---- styles ----\n".len();
        let font = font
            .lines()
            .last()
            .map_or("", |_| "font big: Verdana 14, bold\n");
        let new = format!("{calendar}\n\n{}{font}", &list[start..end]);
        let changed = change(&raw, id, &list[start..end], &new).unwrap();
        let shown = text(&changed, id);
        assert!(section(&shown).ends_with("heading font: big"), "{shown}");

        // Single properties.
        let other = change(&changed, id, "today: blue", "trash: yes").unwrap();
        let other = text(&other, id);
        assert!(section(&other).contains("\ntrash: yes\n"));
        assert!(section(&other).contains("\ntoday: red\n"));
        let font = change(&changed, id, "heading font: big\n", "day font: big\n").unwrap();
        assert!(section(&text(&font, id)).contains("\nday font: big"));
        let wrong = change(&changed, id, "headings: tabs", "headings: simple");
        assert!(wrong.unwrap_err().contains("one of: tabs, plain, none"));
        let twice = change(&changed, id, "today: blue", "today: blue\ntoday: red");
        assert!(twice.unwrap_err().contains("'today' is given twice"));

        let whole = format!("{}\n\n", section(&shown));
        let back = change(&changed, id, &whole, "").unwrap();
        let back = text(&back, id);
        assert_eq!(back.replace("font big: Verdana 14, bold\n", ""), list);
    }

    #[test]
    fn calendars_can_be_without_properties() {
        let (raw, id) = create(NewKind::View, COLUMNS).unwrap();
        let styles = "---- styles ----\n";
        for lines in ["", "\n", "\n\n", "\ntoday: red\n\n"] {
            let new = format!("---- calendar ----\n{lines}{styles}");
            let changed = change(&raw, id, styles, &new).unwrap();
            let shown = text(&changed, id);
            assert!(section(&shown).contains("\ntoday: red\n"), "{lines:?}");
            assert!(section(&shown).contains("\nfirst format: last used\n"));
        }
        let made = create(NewKind::View, &format!("---- calendar ----\n\n{COLUMNS}"));
        let (raw, id) = made.unwrap();
        assert!(section(&text(&raw, id)).contains("\ntoday: red\n"));
    }

    #[test]
    fn headings_of_calendars_have_one_place() {
        let (raw, id) = create(NewKind::View, &format!("{CALENDAR}{COLUMNS}")).unwrap();
        let wrong = change(&raw, id, "grid: none", "grid: none\nheadings: flat");
        assert!(wrong.unwrap_err().contains("in a section of its own"));
    }
}
