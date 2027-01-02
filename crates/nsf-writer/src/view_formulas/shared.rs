//! Columns of a view that come from a shared column. The view has a copy of it.

use nsf_core::{
    decode_lmbcs, encode_lmbcs, stored_unid, Database, DesignKind, FontStyle, Formula, Locale,
    ResolvedNote, Result, SharedUse, Timedate,
};

use super::columns::{differences, ColumnChange, Heading, FLAGS, SECOND_COLUMN};
use super::layout::{number_of, MoreAboutColumn, NewColumn, Rest};
use super::looks::{FACE, SHARED_NAME, TITLE_FACE};
use super::new::NewView;
use super::{
    constant, field, same_name, statements, without_remarks, Column, Format, FLAGS_3, FONTS,
    HAS_HIDE_FORMULA, HIDE_SIZE, IMAGE_SIZE, SHARED, SHARED_FORMULA, VIEW_FORMAT,
};
use crate::edit::{refuse, u16_of};

/// The shared columns of a database, and the views that a click on a title can open.
#[derive(Default)]
pub(crate) struct SharedColumns {
    columns: Vec<SharedColumn>,
    views: Vec<NamedView>,
}

/// The universal ID of a view as it is stored, and its title and aliases.
pub(crate) type NamedView = ([u8; 16], Vec<String>);

struct SharedColumn {
    /// Its title and aliases. Copies have the last one: Designer finds them by it.
    names: Vec<String>,
    column: Column,
    more: MoreAboutColumn,
    /// The typefaces of its fonts, as in [`Format::faces`].
    faces: Vec<String>,
    /// Without one, it shows the field with its name.
    formula: Option<Formula>,
    /// The same as it is in its text.
    text: NewColumn,
}

/// Which of them a view uses is not in the view, and not known.
pub(super) fn several_columns(name: &str) -> String {
    format!("several shared columns have the name '{name}', such as in different languages")
}

impl SharedColumns {
    pub(crate) fn read(db: &Database, notes: &[ResolvedNote]) -> Result<Self> {
        let mut all = Vec::new();
        let names = db.bucket_descriptor_block()?;
        for note in notes {
            let source = db.design_source(note);
            let Some(source) = source.filter(|s| s.kind == DesignKind::SharedColumn) else {
                continue;
            };
            if note.in_trash || note.header.is_likely_deletion_stub() {
                continue;
            }
            let title = &source.title[..];
            let unknown = || refuse(title, "is a shared column with an unknown layout");
            let items = db.note_items(note);
            let item = |wanted: &str| {
                items.iter().find(|i| {
                    let name = names.as_ref().and_then(|n| n.name(i.name_id));
                    name.is_some_and(|n| n.eq_ignore_ascii_case(wanted))
                })
            };
            let design = db.view_design(note)?.ok_or_else(unknown)?;
            let format = item(VIEW_FORMAT).and_then(|i| Format::read(i.data()));
            let mut format = format.ok_or_else(unknown)?;
            let faces = item(FONTS).and_then(|i| i.as_text_list());
            format.faces = faces.unwrap_or_default();
            let view =
                NewView::parse(DesignKind::SharedColumn, title, &source.text(Some(&design)))?;
            let formula = design.columns.first().and_then(|c| c.formula());
            let formula = formula.transpose()?;
            let aliases = source.aliases.iter().cloned();
            let names = std::iter::once(source.title.clone()).chain(aliases);
            all.push(
                SharedColumn::new(names.collect(), format, formula, &view).ok_or_else(unknown)?,
            );
        }
        Ok(Self {
            columns: all,
            views: Vec::new(),
        })
    }

    /// Learn the names of the views in the database, and those of `new` ones.
    pub(crate) fn add_views(&mut self, db: &Database, new: Vec<NamedView>) -> Result<()> {
        let present = db.view_names()?.into_iter();
        let present = present.filter_map(|(id, names)| Some((stored_unid(&id)?, names)));
        self.views = present.chain(new).collect();
        Ok(())
    }

    /// The universal ID of the view with this title, alias or universal ID.
    pub(super) fn view(&self, name: &str) -> std::result::Result<[u8; 16], String> {
        let has = |names: &Vec<String>| names.iter().any(|n| n == name);
        let mut found = self.views.iter().filter(|(_, names)| has(names));
        match (found.next(), found.next()) {
            (Some((id, _)), None) => Ok(*id),
            (Some(_), Some(_)) => Err(format!(
                "several views have the name '{name}'; write the universal ID of one instead"
            )),
            (None, _) => {
                stored_unid(name).ok_or_else(|| format!("there is no view or folder '{name}'"))
            }
        }
    }

    /// Add one that does not exist yet.
    pub(crate) fn add(&mut self, view: &NewView, locale: &Locale, created: Timedate) -> Result<()> {
        let views = Self {
            columns: Vec::new(),
            views: self.views.clone(),
        };
        let format = view.format(true, &views, locale, created)?;
        let fail = |detail: String| refuse(&view.title, detail);
        let text = view.columns.first().map_or("", |c| &c.formula);
        let formula = match text {
            "" => None,
            text => Some(Formula::parse(text, locale).map_err(|e| fail(e.to_string()))?),
        };
        let names = std::iter::once(&view.title).chain(&view.aliases);
        let new = SharedColumn::new(names.cloned().collect(), format, formula, view);
        self.columns
            .push(new.ok_or_else(|| fail("a shared column is always a single one".into()))?);
        Ok(())
    }

    fn find(&self, name: &str) -> std::result::Result<&SharedColumn, String> {
        let has_name = |c: &&SharedColumn| c.names.iter().any(|n| n == name);
        let mut found = self.columns.iter().filter(has_name);
        match (found.next(), found.next()) {
            (Some(column), None) => Ok(column),
            (Some(_), Some(_)) => Err(several_columns(name)),
            (None, _) => Err(format!("there is no shared column {name}")),
        }
    }
}

impl SharedColumn {
    fn new(
        names: Vec<String>,
        mut format: Format,
        formula: Option<Formula>,
        view: &NewView,
    ) -> Option<Self> {
        let [text] = &view.columns[..] else {
            return None;
        };
        let more = Rest::read(&format.rest, format.columns.len())?;
        let [more] = <[MoreAboutColumn; 1]>::try_from(more.columns).ok()?;
        Some(Self {
            names,
            column: format.columns.pop()?,
            more,
            faces: format.faces,
            formula,
            text: text.clone(),
        })
    }

    /// The field that it shows, if it does nothing else.
    fn field(&self) -> Option<String> {
        match &self.formula {
            Some(formula) => field(formula).map(str::to_owned),
            None if self.column.constant.is_empty() => Some(decode_lmbcs(&self.column.name)),
            None => None,
        }
    }

    /// What the lines of a view say in another way than the shared column.
    fn differences(
        &self,
        given: &NewColumn,
        heading: &Heading<'_>,
        shared: &SharedUse,
        taking: &Taking<'_>,
    ) -> std::result::Result<Differences, String> {
        let (locale, now) = (taking.locale, taking.now);
        let mut out = Differences::default();
        let lines = |text: &str| -> Vec<String> {
            text.trim_end()
                .lines()
                .map(|l| l.trim_end().into())
                .collect()
        };
        if !given.formula.is_empty() && lines(&given.formula) != lines(&self.text.formula) {
            let new = Formula::parse(&given.formula, locale).map_err(|e| e.to_string())?;
            // Comments and layout matter only for a new column.
            let is_same = match &self.formula {
                _ if taking.is_new => false,
                Some(old) => {
                    let compiled = |formula: &Formula| {
                        let compiled = formula.compile_column("x", locale, now);
                        let compiled = compiled.map_err(|e| e.to_string())?;
                        Ok::<_, String>(statements(&compiled).map(|s| without_remarks(&s)))
                    };
                    compiled(old)? == compiled(&new)?
                }
                None => self.field().is_some_and(|own| {
                    field(&new).is_some_and(|f| f.to_lowercase() == own.to_lowercase())
                }),
            };
            out.formula = (!is_same).then_some(new);
        }
        if heading.is_short || shared.formula_only {
            return Ok(out);
        }
        out.properties = differences(&Heading::parse(&self.text.heading)?, heading);
        for (own, new, change) in [
            (
                &self.text.font,
                &given.font,
                ColumnChange::Font as fn(FontStyle) -> ColumnChange,
            ),
            (
                &self.text.title_font,
                &given.title_font,
                ColumnChange::TitleFont,
            ),
        ] {
            if let (Some(own), Some(new)) = (own, new) {
                out.properties
                    .extend((own != new).then(|| change(new.clone())));
            }
        }
        if given.numbers != self.text.numbers {
            out.properties
                .push(ColumnChange::Numbers(given.numbers.clone()));
        }
        if given.dates != self.text.dates {
            out.properties
                .push(ColumnChange::Dates(given.dates.clone()));
        }
        if given.names != self.text.names {
            out.properties
                .push(ColumnChange::Names(given.names.clone()));
        }
        if given.twistie_image != self.text.twistie_image {
            let image = given.twistie_image.clone();
            out.properties.push(ColumnChange::TwistieImage(image));
        }
        if given.opens != self.text.opens {
            // Before the others: a click can sort the view instead.
            let at = match given.opens.is_empty() {
                true => 0,
                false => out.properties.len(),
            };
            let change = ColumnChange::Opens(given.opens.clone());
            out.properties.insert(at, change);
        }
        Ok(out)
    }
}

#[derive(Default)]
struct Differences {
    formula: Option<Formula>,
    properties: Vec<ColumnChange>,
}

/// The old and the new name of a column.
pub(super) type Renamed = (Vec<u8>, Vec<u8>);

/// What [`Format::take_shared`] needs besides the column.
pub(super) struct Taking<'a> {
    pub all: &'a SharedColumns,
    pub locale: &'a Locale,
    pub now: Timedate,
    /// The number of the last name such as `$5` that was in use.
    pub taken: usize,
    /// The column was not in the view before.
    pub is_new: bool,
}

impl Format {
    /// Make a column from a shared one, take only the formula from there, or make it an
    /// own one of the view, as its line says. The other properties in the line are not set here
    /// for the last two.
    ///
    /// A copy can be older than the shared column, or have a width of its own. So a new column
    /// is as its lines say. A present one that becomes a copy has to be the same.
    ///
    /// Returns the old and the new name if the column gets another.
    pub(super) fn take_shared(
        &mut self,
        at: usize,
        given: &NewColumn,
        taking: &Taking<'_>,
    ) -> std::result::Result<Option<Renamed>, String> {
        let heading = Heading::parse(&given.heading)?;
        let rest = Rest::read(&self.rest, self.columns.len());
        let mut rest = rest.ok_or("the columns have an unknown layout")?;
        if at >= self.columns.len() {
            return Err("there is no such column".into());
        }
        let flags_of = |more: &MoreAboutColumn| u16_of(&more.about, FLAGS_3);
        let put_flags = |more: &mut MoreAboutColumn, flags: usize| {
            more.about[FLAGS_3..FLAGS_3 + 2].copy_from_slice(&(flags as u16).to_le_bytes());
        };
        let Some(shared) = &heading.shared else {
            let more = &mut rest.columns[at];
            put_flags(more, flags_of(more) & !(SHARED | SHARED_FORMULA));
            more.optional[SHARED_NAME].clear();
            self.rest = rest.write();
            return Ok(None);
        };
        if !rest.has_place_for_more() {
            return Err(
                "the view was saved by an old version of Notes, which had no shared \
                        columns"
                    .into(),
            );
        }
        let source = taking.all.find(&shared.name)?;
        let new = source.differences(given, &heading, shared, taking)?;
        let formula = new.formula.as_ref().or(source.formula.as_ref());
        if !taking.is_new {
            let name = &shared.name;
            if new.formula.is_some() {
                return Err(format!(
                    "the shared column {name} has another formula; without a formula, the column \
                     gets that one"
                ));
            }
            if !new.properties.is_empty() {
                return Err(format!(
                    "the shared column {name} has other properties; '(shared column {name})' \
                     instead of all properties is enough"
                ));
            }
        }

        let (name, is_other) = self.name_for(at, source, formula, taking)?;
        let old = &self.columns[at];
        let old_name = old.name.clone();
        let mut column = match shared.formula_only {
            false => source.column.clone(),
            true => Column {
                formula: source.column.formula.clone(),
                constant: Vec::new(),
                ..old.clone()
            },
        };
        column.name = name;
        // The names of variables are made from the name.
        let is_same = column.name == source.column.name && new.formula.is_none();
        if let Some(formula) = formula.filter(|_| !is_same || shared.formula_only) {
            let name = decode_lmbcs(&column.name);
            let compiled = formula.compile_column(&name, taking.locale, taking.now);
            column.formula = compiled.map_err(|e| e.to_string())?;
        }
        if shared.formula_only || new.formula.is_some() {
            let constant = formula.and_then(constant);
            let constant = constant.filter(|_| column.can_be_constant());
            column.constant = constant.unwrap_or_default();
        }
        if !shared.formula_only {
            if u16_of(&column.data, FLAGS) & SECOND_COLUMN != 0 {
                return Err(format!(
                    "the shared column {} needs a second one",
                    shared.name
                ));
            }
            let mut more = source.more.clone();
            let own_face = column.data[FACE];
            column.data[FACE] = self.face_from(own_face, &source.faces)?;
            // The first number is not lost while the second one is searched.
            self.columns[at].data[FACE] = column.data[FACE];
            more.about[TITLE_FACE] = self.face_from(more.about[TITLE_FACE], &source.faces)?;
            if !heading.is_short {
                put_hide_formula(&mut more, given, taking)?;
            }
            rest.columns[at] = more;
        }
        let more = &mut rest.columns[at];
        let bits = match shared.formula_only {
            true => SHARED | SHARED_FORMULA,
            false => SHARED,
        };
        put_flags(more, flags_of(more) & !SHARED_FORMULA | bits);
        more.optional[SHARED_NAME] =
            super::looks::sized(&encode_lmbcs(source.names.last().unwrap_or(&shared.name)))?;
        self.columns[at] = column;
        self.rest = rest.write();
        if is_other {
            self.count_name(at);
        }
        for change in &new.properties {
            self.change(at, change, taking)?;
        }
        let new_name = &self.columns[at].name;
        let is_renamed = !old_name.is_empty() && *new_name != old_name;
        Ok(is_renamed.then(|| (old_name, new_name.clone())))
    }

    /// The name of the column in the view, and whether it is a free one.
    fn name_for(
        &self,
        at: usize,
        source: &SharedColumn,
        formula: Option<&Formula>,
        taking: &Taking<'_>,
    ) -> std::result::Result<(Vec<u8>, bool), String> {
        let old = &self.columns[at];
        let has = |name: &[u8]| {
            let mut others = self.columns.iter().enumerate().filter(|(i, _)| *i != at);
            others.any(|(_, c)| c.name.eq_ignore_ascii_case(name))
        };
        let shown = match formula {
            Some(formula) => field(formula).map(str::to_owned),
            None => source.field(),
        };
        if let Some(field) = shown {
            if same_name(&old.name, &field) {
                return Ok((old.name.clone(), false));
            }
            let mut others = self.columns.iter().enumerate().filter(|(i, _)| *i != at);
            let is_taken = others.any(|(_, c)| same_name(&c.name, &field) && !c.shows_field());
            // With a formula for the field, other names are possible as well.
            let needs_field = formula.is_none();
            if needs_field && is_taken {
                let detail = format!("the name {field} belongs to another column");
                return Err(detail + ", which has a formula");
            }
            if needs_field && taking.is_new && !old.name.is_empty() {
                let detail = format!("the shared column shows the field {field}, which is also");
                return Err(detail + " the name of the column");
            }
            let is_free = old.name.is_empty() || !taking.is_new && old.shows_field();
            if needs_field || is_free && !is_taken {
                return Ok((encode_lmbcs(&field), false));
            }
        }
        let stays = match taking.is_new {
            true => !old.name.is_empty() && !has(&old.name),
            false => !old.name.is_empty() && !old.shows_field(),
        };
        if stays {
            return Ok((old.name.clone(), false));
        }
        if taking.is_new && !old.name.is_empty() && number_of(&old.name).is_none() {
            let name = decode_lmbcs(&old.name);
            return Err(format!("another column has the name {name}"));
        }
        // Names such as `$Private` say something; those of fields would hide the field.
        let own = &source.column.name;
        let free = self.new_name_after(taking.taken);
        let is_free = match (number_of(own), number_of(&free)) {
            (Some(own), Some(free)) => own >= free,
            _ => own.starts_with(b"$"),
        };
        if own.is_empty() && !source.column.constant.is_empty() || is_free && !has(own) {
            return Ok((own.clone(), true));
        }
        Ok((free, true))
    }
}

/// The view can hide its copy in another way than the shared column.
fn put_hide_formula(
    more: &mut MoreAboutColumn,
    given: &NewColumn,
    taking: &Taking<'_>,
) -> std::result::Result<(), String> {
    let fail = |e: String| format!("hidden when: {e}");
    let compiled = match &given.hidden_when[..] {
        "" => Vec::new(),
        text => {
            let formula = Formula::parse(text, taking.locale).map_err(|e| fail(e.to_string()))?;
            let compiled = formula.compile(taking.locale, taking.now);
            compiled.map_err(|e| fail(e.to_string()))?
        }
    };
    let size = u16_of(&more.about, HIDE_SIZE);
    debug_assert_eq!(size + u16_of(&more.about, IMAGE_SIZE), more.hides.len());
    let new = u16::try_from(compiled.len()).map_err(|_| fail("does not fit".into()))?;
    let flags = u16_of(&more.about, FLAGS_3) & !HAS_HIDE_FORMULA;
    let flags = flags | if new > 0 { HAS_HIDE_FORMULA } else { 0 };
    more.hides.splice(..size, compiled);
    more.about[HIDE_SIZE..HIDE_SIZE + 2].copy_from_slice(&new.to_le_bytes());
    more.about[FLAGS_3..FLAGS_3 + 2].copy_from_slice(&(flags as u16).to_le_bytes());
    Ok(())
}

/// Do these changes need the shared columns of the database?
pub(crate) fn needs_shared<'a>(mut headings: impl Iterator<Item = &'a str>) -> bool {
    headings.any(|h| Heading::parse(h).is_ok_and(|h| h.shared.is_some()))
}

#[cfg(test)]
mod tests {
    use super::super::{replace_view_formulas, views_with_shared_column, ViewFormulas};
    use super::*;
    use crate::edit::find_note;
    use crate::{create_database, create_design, NewDesign, NewKind};

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };
    const TOTAL: &str = "title: Total\nalias: c.Total\n\n---- styles ----\n\
                         font default: Georgia 10\nfont titles: Arial 9, bold\n\n\
                         ---- columns ----\n\
                         column 1: $1 \"Total\" (width 12, click ascending, right, sum)\n    \
                         x := Price; x * 2\n  hidden when:\n    Price = 1\n  \
                         numbers: fixed, 2 decimals\n";
    const STATUS: &str = "title: Status\n\n---- columns ----\n\
                          column 1: Status \"Status\" (width 8, ascending, category)\n";
    const VIEW: &str = "title: V\n\n---- columns ----\nselection:\n    SELECT @All\n";

    fn add(raw: &[u8], elements: &[(NewKind, &str)]) -> Result<(Vec<u8>, Vec<u32>)> {
        let new: Vec<_> = (elements.iter())
            .map(|(kind, text)| NewDesign {
                kind: *kind,
                title: "x",
                contents: text.as_bytes(),
            })
            .collect();
        create_design(&Database::open(raw).unwrap(), &new, &Locale::us(), TIME)
    }

    /// Both shared columns and a view with these columns.
    fn database(columns: &str) -> Result<(Vec<u8>, Vec<u32>)> {
        let raw = create_database("Test", TIME).unwrap();
        let view = format!("{VIEW}{columns}");
        // The view comes first and needs what comes after it.
        let elements = [
            (NewKind::View, &view[..]),
            (NewKind::SharedColumn, TOTAL),
            (NewKind::SharedColumn, STATUS),
        ];
        add(&raw, &elements)
    }

    fn text(raw: &[u8], id: u32) -> String {
        let db = Database::open(raw).unwrap();
        let note = find_note(&db, id, "").unwrap();
        let source = db.design_source(&note).unwrap();
        source.text(db.view_design(&note).unwrap().as_ref())
    }

    /// The lines of the columns.
    fn columns(raw: &[u8], id: u32) -> Vec<String> {
        let text = text(raw, id);
        let lines = text.lines().filter_map(|l| l.strip_prefix("column "));
        lines.map(|l| l[3..].to_owned()).collect()
    }

    fn edit(raw: &[u8], id: u32, change: impl Fn(&str) -> String) -> Result<Vec<u8>> {
        let present = text(raw, id);
        let formulas = ViewFormulas::from_text(&present, &change(&present))?;
        let db = Database::open(raw).unwrap();
        replace_view_formulas(&db, &[(id, formulas)], &Locale::us(), TIME)
    }

    #[test]
    fn views_are_made_with_shared_columns() {
        let (raw, ids) = database(
            "column 1: (shared column Status)\ncolumn 2: \"A\" (width 5)\n    A + 1\n\
             column 3: (shared column c.Total)\ncolumn 4: (shared column Total)\n\
             column 5: \"Own\" (width 7, formula of shared column Total)\n",
        )
        .unwrap();
        let expected = [
            "Status \"Status\" (width 8, ascending, category, shared column Status)",
            "$1 \"A\" (width 5)",
            "$2 \"Total\" (width 12, click ascending, right, sum, shared column c.Total)",
            "$3 \"Total\" (width 12, click ascending, right, sum, shared column c.Total)",
            "$4 \"Own\" (width 7, formula of shared column c.Total)",
        ];
        assert_eq!(columns(&raw, ids[0]), expected);
        let whole = text(&raw, ids[0]);
        assert_eq!(whole.matches("x := Price; x * 2").count(), 3);
        assert_eq!(whole.matches("Price = 1").count(), 2);
        assert_eq!(whole.matches("numbers: fixed, 2 decimals").count(), 2);
        // Its fonts have other numbers here.
        assert!(whole.contains("Georgia 10"), "{whole}");
        assert!(whole.contains("Arial 9, bold"), "{whole}");
        // The text of the shared column is the one that it was made from.
        assert!(text(&raw, ids[1]).contains("x := Price; x * 2\n  numbers: fixed, 2 decimals"));

        let db = Database::open(&raw).unwrap();
        let uses = views_with_shared_column(&db, ids[1]).unwrap();
        let uses: Vec<_> = uses.iter().map(|u| (u.column, u.formula_only)).collect();
        assert_eq!(uses, [(2, false), (3, false), (4, true)]);

        // Views of templates have copies with another width or an older formula.
        let (raw, ids) = database(
            "column 1: \"Total\" (width 13, right, shared column Total)\n    Price * 3\n\
             column 2: \"T\" (width 9, formula of shared column Total)\n    Price * 3\n\
             column 3: \"T\" (width 9, formula of shared column Total)\n    REM {why};\n    \
             x := Price; x * 2\n",
        )
        .unwrap();
        let expected = [
            "$1 \"Total\" (width 13, right, shared column c.Total)",
            "$2 \"T\" (width 9, formula of shared column c.Total)",
            "$3 \"T\" (width 9, formula of shared column c.Total)",
        ];
        assert_eq!(columns(&raw, ids[0]), expected);
        assert_eq!(text(&raw, ids[0]).matches("Price * 3").count(), 2);
        assert!(text(&raw, ids[0]).contains("REM {why}"));
        assert!(!text(&raw, ids[0]).contains("numbers: "));
    }

    #[test]
    fn a_view_is_the_same_from_its_text() {
        let (raw, ids) = database(
            "column 1: (shared column Status)\ncolumn 2: (shared column c.Total)\n\
             column 3: \"Own\" (width 7, formula of shared column Total)\n",
        )
        .unwrap();
        let whole = text(&raw, ids[0]);
        let copy = whole.replacen("title: V", "title: W", 1);
        let (copied, new) = add(&raw, &[(NewKind::View, &copy)]).unwrap();
        assert_eq!(text(&copied, new[0]), copy);
    }

    #[test]
    fn a_new_formula_goes_everywhere_and_a_title_to_copies() {
        let (raw, ids) = database(
            "column 1: (shared column Total)\n\
             column 2: \"Own\" (width 7, formula of shared column Total)\n",
        )
        .unwrap();
        let change = |t: &str| t.replace("\"Total\"", "\"Sum\"").replace("x * 2", "x * 3");
        let new = edit(&raw, ids[1], change).unwrap();
        assert!(columns(&new, ids[0])[0].starts_with("$1 \"Sum\" (width 12"));
        assert!(columns(&new, ids[0])[1].starts_with("$2 \"Own\" (width 7"));
        assert_eq!(text(&new, ids[0]).matches("x * 3").count(), 2);

        // A view that gets the column in the same step gets the new one.
        let (raw, more) = add(&raw, &[(NewKind::View, &VIEW.replace(": V", ": W"))])
            .map(|(raw, ids)| (raw, ids[0]))
            .unwrap();
        let formulas = |id: u32, change: &dyn Fn(&str) -> String| {
            let present = text(&raw, id);
            ViewFormulas::from_text(&present, &change(&present)).unwrap()
        };
        let all = "    SELECT @All\n";
        let insert = |t: &str| t.replace(all, &format!("{all}column 1: (shared column Total)\n"));
        let all = [
            (more, formulas(more, &insert)),
            (ids[1], formulas(ids[1], &change)),
        ];
        let db = Database::open(&raw).unwrap();
        let new = replace_view_formulas(&db, &all, &Locale::us(), TIME).unwrap();
        assert!(text(&new, more).contains("x * 3"));
    }

    #[test]
    fn columns_become_shared_and_back() {
        let (raw, ids) = database(
            "column 1: A \"A\" (width 5, click descending, then by B ascending)\n\
             column 2: B \"B\" (width 6)\n",
        )
        .unwrap();
        let view = ids[0];
        let line = "column 2: B \"B\" (width 6)";
        let to = |new: &str| edit(&raw, view, |t| t.replace(line, new));
        let new = to("column 2: B (shared column Total)").unwrap();
        // It no longer shows the field, so it needs another name.
        assert_eq!(
            columns(&new, view)[1],
            "$1 \"Total\" (width 12, click ascending, right, sum, shared column c.Total)"
        );
        assert!(columns(&new, view)[0].contains("then by $1 ascending"));
        // The text that is still in the editor means the same, with and without the name.
        for name in ["", "$1 "] {
            let short = format!("column 2: {name}(shared column Total)");
            let same = edit(&new, view, |t| {
                let start = t.find("column 2:").unwrap();
                let end = start + t[start..].find("\n----").unwrap();
                format!("{}{short}\n{}", &t[..start], &t[end..])
            });
            assert_eq!(columns(&same.unwrap(), view), columns(&new, view), "{name}");
        }

        // So does the line of a column with only the formula.
        let line = "\"T\" (width 9, formula of shared column Total)";
        let one = to(&format!("column 2: {line}")).unwrap();
        let same = edit(&one, view, |t| {
            let start = t.find("column 2:").unwrap();
            let end = start + t[start..].find("\n----").unwrap();
            format!("{}column 2: {line}\n{}", &t[..start], &t[end..])
        });
        assert_eq!(columns(&same.unwrap(), view), columns(&one, view));

        // It belongs to the view again, and can be changed.
        let own = edit(&new, view, |t| {
            let t = t.replace(", shared column c.Total)", ", hidden)");
            t.replace("right, sum, hidden", "hidden, right, sum")
        });
        let own = own.unwrap();
        assert_eq!(
            columns(&own, view)[1],
            "$1 \"Total\" (width 12, click ascending, hidden, right, sum)"
        );
        assert_eq!(
            text(&own, view).matches("x := Price; x * 2").count(),
            1,
            "it keeps the formula"
        );
        // With other properties, it is not clear what is meant.
        for (line, expected) in [
            ("(width 6, shared column Total)", "other properties"),
            (
                "(width 6, formula of shared column Total)\n    B * 3",
                "another formula",
            ),
        ] {
            let error = to(&format!("column 2: B \"B\" {line}")).unwrap_err();
            assert!(error.to_string().contains(expected), "{error}");
        }
        // Only the formula.
        let line = "column 2: B \"B\" (width 9, sum, formula of shared column c.Total)";
        let formula = to(line).unwrap();
        let expected = "$1 \"B\" (width 9, sum, formula of shared column c.Total)";
        assert_eq!(columns(&formula, view)[1], expected);
        assert!(text(&formula, view).contains("x * 2"));
        let wide = edit(&formula, view, |t| t.replace("width 9", "width 10")).unwrap();
        assert!(columns(&wide, view)[1].contains("width 10"));
        let error = edit(&formula, view, |t| t.replace("x * 2", "x * 3")).unwrap_err();
        assert!(error.to_string().contains("shared column"), "{error}");
    }

    #[test]
    fn wrong_shared_columns_are_refused() {
        for (line, expected) in [
            ("(shared column Nothing)", "no shared column Nothing"),
            ("\"T\" (shared column Total)", "come from the shared column"),
            ("(shared column Total)\n    A + 1", "remove the lines"),
            (
                "(shared column Total)\n  numbers: fixed, 2 decimals",
                "remove the lines",
            ),
            ("Price (shared column Status)", "the field Status"),
        ] {
            let error = database(&format!("column 1: {line}\n")).unwrap_err();
            assert!(error.to_string().contains(expected), "{line}: {error}");
        }
        let raw = create_database("Test", TIME).unwrap();
        for (text, expected) in [
            (format!("{STATUS}column 2: A (width 1)\n"), "single one"),
            ("---- columns ----\n".into(), "single one"),
            (
                STATUS.replace("category", "shared column A"),
                "from another one",
            ),
            (
                STATUS.replace("---- col", "---- view ----\ngrid: none\n\n---- col"),
                "no options",
            ),
            (
                STATUS.replace("column 1", "selection:\n    SELECT A = 1\ncolumn 1"),
                "no selection",
            ),
        ] {
            let error = add(&raw, &[(NewKind::SharedColumn, &text)]).unwrap_err();
            assert!(error.to_string().contains(expected), "{text}: {error}");
        }
    }

    #[test]
    fn a_shared_column_in_two_languages_is_unclear() {
        let (raw, _) = database("column 1: \"A\" (width 5)\n    A\n").unwrap();
        let variant = |language: &str| {
            let (title, rest) = TOTAL.split_once("\n\n").unwrap();
            format!("{title}\nlanguage: {language}\n\n{rest}")
        };
        let raw = create_database("Test", TIME).map(|_| raw).unwrap();
        // The one that is there has no language.
        assert!(add(&raw, &[(NewKind::SharedColumn, &variant("de"))]).is_ok());
        let raw = create_database("Test", TIME).unwrap();
        let view = format!("{VIEW}column 1: (shared column Total)\n");
        let (de, en) = (variant("de"), variant("en"));
        let one = [(NewKind::View, &view[..]), (NewKind::SharedColumn, &de)];
        assert!(add(&raw, &one).is_ok());
        let two = [one[0], one[1], (NewKind::SharedColumn, &en[..])];
        let error = add(&raw, &two).unwrap_err().to_string();
        assert!(error.contains("several"), "{error}");
    }
}
