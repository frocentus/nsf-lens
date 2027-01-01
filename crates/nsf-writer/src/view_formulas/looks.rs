//! Fonts of the columns, how they show numbers and dates, and the names of the
//! fonts in the section `styles`.

use nsf_core::{
    encode_lmbcs, is_style_name, stored_column_styles, ColumnLook, FontStyle, StyleLook, TextStyle,
    DEFAULT_STYLE, TITLE_STYLE,
};

use super::calendar::CalendarLines;
use super::layout::{NewColumn, Rest};
use super::{Format, Part, Place};
use crate::edit::u16_of;

/// The line above the styles.
pub(super) const HEADING: &str = "---- styles ----";
/// Notes has numbers of its own for the typefaces below.
const FIRST_FACE: u8 = 5;
const TITLE_HIDDEN: usize = 0x1000;
/// The formats for dates, numbers and names, the hidden title and what came later, in the
/// optional parts of a column.
const DATES: usize = 0;
const NUMBERS: usize = 1;
const NAMES: usize = 2;
const TITLE: usize = 3;
pub(super) const SHARED_NAME: usize = 4;
const MORE: usize = 5;
/// The fonts of the values and the title, in the two parts of a column.
pub(super) const FACE: usize = 14;
pub(super) const TITLE_FACE: usize = 2;

/// Lines below a column that are about its look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LookLine {
    Font,
    TitleFont,
    Numbers,
    Dates,
    Names,
    TwistieImage,
    /// The view that a click on the title opens.
    Opens,
}

impl LookLine {
    /// The kind of a line and its value.
    pub(super) fn parse(line: &str) -> Option<(Self, &str)> {
        let (name, value) = line.strip_prefix("  ")?.split_once(':')?;
        let kind = match name {
            "font" => Self::Font,
            "title font" => Self::TitleFont,
            "numbers" => Self::Numbers,
            "dates" => Self::Dates,
            "names" => Self::Names,
            "twistie image" => Self::TwistieImage,
            "click opens" => Self::Opens,
            _ => return None,
        };
        Some((kind, value.trim()))
    }
}

/// The lines about the look of a column.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct LookLines {
    font: Option<String>,
    title_font: Option<String>,
    numbers: Option<String>,
    dates: Option<String>,
    names: Option<String>,
    /// A name between quotes, or a formula behind an empty line.
    twistie_image: Option<String>,
    opens: Option<String>,
}

impl LookLines {
    pub(super) fn add(&mut self, part: &Part) -> Result<(), String> {
        let fail = |detail: String| Err(format!("line {}: {detail}", part.number));
        let Some((kind, value)) = LookLine::parse(&part.line) else {
            return fail("this is not understood".into());
        };
        let value = match (kind, value) {
            (LookLine::TwistieImage, "") if !part.text.is_empty() => part.formula_below()?,
            _ if !part.text.is_empty() => {
                return fail("the lines below are not understood".into());
            }
            (_, value) => value.to_owned(),
        };
        let value = &value[..];
        let place = match kind {
            LookLine::Font => &mut self.font,
            LookLine::TitleFont => &mut self.title_font,
            LookLine::Numbers => &mut self.numbers,
            LookLine::Dates => &mut self.dates,
            LookLine::Names => &mut self.names,
            LookLine::TwistieImage => &mut self.twistie_image,
            LookLine::Opens => &mut self.opens,
        };
        if value.is_empty() {
            return fail("the value is missing; without the line, the usual one counts".into());
        }
        // The formats are checked with a column that has nothing else.
        let result = match kind {
            _ if value == "unknown" => Ok(()),
            LookLine::Numbers => plain_look().set_numbers(value),
            LookLine::Dates => plain_look().set_dates(value),
            LookLine::Names => plain_look().set_names(value),
            LookLine::TwistieImage if value.starts_with('\n') => Ok(()),
            LookLine::TwistieImage => plain_look().set_twistie_image(value),
            LookLine::Opens => Ok(()),
            _ => match is_style_name(value) {
                true => Ok(()),
                false => Err(format!("'{value}' is not the name of a font")),
            },
        };
        if let Err(detail) = result {
            return fail(detail);
        }
        match place.replace(value.to_owned()) {
            None => Ok(()),
            Some(_) => fail("this is given twice for the column".into()),
        }
    }

    /// The names of the fonts for the values and the title.
    pub(super) fn fonts(&self) -> (String, String) {
        let name = |given: &Option<String>, usual: &str| given.as_deref().unwrap_or(usual).into();
        (
            name(&self.font, DEFAULT_STYLE),
            name(&self.title_font, TITLE_STYLE),
        )
    }

    pub(super) fn numbers(&self) -> &str {
        self.numbers.as_deref().unwrap_or_default()
    }

    pub(super) fn dates(&self) -> &str {
        self.dates.as_deref().unwrap_or_default()
    }

    pub(super) fn names(&self) -> &str {
        self.names.as_deref().unwrap_or_default()
    }

    pub(super) fn twistie_image(&self) -> &str {
        let image = self.twistie_image.as_deref();
        image.filter(|i| *i != "none").unwrap_or_default()
    }

    pub(super) fn opens(&self) -> &str {
        self.opens.as_deref().unwrap_or_default()
    }

    /// Fill in what has no font.
    pub(super) fn complete(&self, column: &mut NewColumn) {
        column.numbers = self.numbers().to_owned();
        column.dates = self.dates().to_owned();
        column.names = self.names().to_owned();
        column.twistie_image = self.twistie_image().to_owned();
        column.opens = self.opens().to_owned();
    }
}

fn plain_look() -> ColumnLook {
    ColumnLook {
        column: super::new::COLUMN.to_vec(),
        about: super::new::ABOUT_COLUMN.to_vec(),
        ..ColumnLook::default()
    }
}

/// The section `styles` of a view.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Styles {
    is_given: bool,
    all: Vec<TextStyle>,
}

impl Styles {
    /// Takes the lines of the section out of the others.
    pub(super) fn take(parts: &mut Vec<&Part>) -> Result<Self, String> {
        let mut out = Self {
            is_given: parts.iter().any(|p| p.line == HEADING),
            all: Vec::new(),
        };
        for part in parts.iter().filter(|p| p.place == Some(Place::Style)) {
            let fail = |detail: String| Err(format!("line {}: {detail}", part.number));
            if !part.text.is_empty() {
                return fail("the lines below are not understood".into());
            }
            let style = match TextStyle::parse(&part.line) {
                Ok(style) => style,
                Err(detail) => return fail(detail),
            };
            if !style.is_font() {
                return fail("the columns of a view have no paragraph styles, only fonts".into());
            }
            if out.all.iter().any(|s| s.name == style.name) {
                return fail(format!("the font '{}' is given twice", style.name));
            }
            out.all.push(style);
        }
        parts.retain(|p| p.place != Some(Place::Style) && p.line != HEADING);
        Ok(out)
    }

    pub(super) fn is_missing(&self, before: &Self) -> bool {
        before.is_given && !self.is_given
    }

    pub(super) fn font(&self, name: &str) -> Option<&FontStyle> {
        let style = self.all.iter().find(|s| s.name == name)?;
        match &style.look {
            StyleLook::Font(font) => Some(font),
            StyleLook::Paragraph(_) | StyleLook::Cell(_) => None,
        }
    }

    /// The fonts of a column, which has to name them if they are not declared.
    pub(super) fn fonts_of(
        &self,
        part: &Part,
        look: &LookLines,
    ) -> Result<[Option<FontStyle>; 2], String> {
        let (value, title) = look.fonts();
        let find = |name: &str, usual: &str| match self.font(name) {
            Some(font) => Ok(Some(font.clone())),
            None if name == usual && !self.is_given => Ok(None),
            None => Err(format!(
                "line {}: there is no font '{name}' in the section 'styles'",
                part.number
            )),
        };
        Ok([find(&value, DEFAULT_STYLE)?, find(&title, TITLE_STYLE)?])
    }

    /// Does the text have names that are not made by the program?
    pub(super) fn has_names(&self) -> bool {
        let is_made = |name: &str| {
            let digits = name.strip_prefix(['f', 't', 'c']).unwrap_or_default();
            [DEFAULT_STYLE, TITLE_STYLE].contains(&name)
                || !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
        };
        self.all.iter().any(|s| !is_made(&s.name))
    }

    /// The lines for the item that keeps the names.
    pub(super) fn stored(
        &self,
        columns: &[(String, String)],
        calendar: &CalendarLines,
    ) -> Vec<String> {
        stored_column_styles(&self.all, columns, &calendar.font_names())
    }
}

impl Format {
    /// The look of a column, with what else is known about it.
    pub(super) fn change_look(
        &mut self,
        index: usize,
        change: &dyn Fn(&mut ColumnLook) -> Result<(), String>,
    ) -> Result<(), String> {
        let rest = Rest::read(&self.rest, self.columns.len());
        let mut rest = rest.ok_or("the columns have an unknown layout")?;
        let more = &mut rest.columns[index];
        let column = &mut self.columns[index];
        let is_hidden = |about: &[u8]| u16_of(about, super::FLAGS_3) & TITLE_HIDDEN != 0;
        let was_hidden = is_hidden(&more.about);
        let hide_size = u16_of(&more.about, super::HIDE_SIZE);
        let mut look = ColumnLook {
            column: column.data.clone(),
            about: more.about.clone(),
            dates: more.optional[DATES].clone(),
            numbers: more.optional[NUMBERS].clone(),
            more: more.optional[MORE].clone(),
            image: more.hides.split_off(hide_size.min(more.hides.len())),
            names: more.optional[NAMES].clone(),
        };
        change(&mut look)?;
        column.data = look.column;
        more.about = look.about;
        more.optional[DATES] = look.dates;
        more.optional[NUMBERS] = look.numbers;
        more.optional[MORE] = look.more;
        more.optional[NAMES] = look.names;
        more.hides.extend(look.image);
        // A hidden title is in another place.
        if is_hidden(&more.about) != was_hidden {
            let place = &mut more.optional[TITLE];
            if was_hidden {
                column.title = place.split_off(2.min(place.len()));
                place.clear();
            } else {
                *place = sized(&std::mem::take(&mut column.title))?;
            }
        }
        let has_more = more.optional.iter().any(|part| !part.is_empty());
        if has_more && !rest.has_place_for_more() {
            return Err(
                "the view was saved by an old version of Notes, which had no such \
                        properties of columns"
                    .into(),
            );
        }
        self.rest = rest.write();
        Ok(())
    }

    pub(super) fn set_title(&mut self, index: usize, title: &str) -> Result<(), String> {
        let title = encode_lmbcs(title);
        if self.flags_3(index).unwrap_or(0) & TITLE_HIDDEN == 0 {
            self.columns[index].title = title;
            return Ok(());
        }
        let rest = Rest::read(&self.rest, self.columns.len());
        let mut rest = rest.ok_or("the columns have an unknown layout")?;
        rest.columns[index].optional[TITLE] = sized(&title)?;
        self.rest = rest.write();
        Ok(())
    }

    pub(super) fn set_font(
        &mut self,
        index: usize,
        title: bool,
        font: &FontStyle,
    ) -> Result<(), String> {
        let face = self.face(font)?;
        self.change_look(index, &|look| look.set_font(title, face, font))
    }

    /// The number of a typeface, which can be a new one.
    fn face(&mut self, font: &FontStyle) -> Result<u8, String> {
        self.face_with(font, &[])
    }

    /// `others` are numbers that something else than a column has.
    pub(super) fn face_with(&mut self, font: &FontStyle, others: &[u8]) -> Result<u8, String> {
        match font.known_face() {
            Some(number) => Ok(number),
            None => self.face_named(&font.face, others),
        }
    }

    /// The number that a typeface of another view or shared column has here.
    pub(super) fn face_from(&mut self, number: u8, faces: &[String]) -> Result<u8, String> {
        let mut all = faces.chunks_exact(3);
        match all.find(|f| f[0].parse() == Ok(number)) {
            Some(face) if number >= FIRST_FACE => self.face_named(&face[2], &[]),
            _ => Ok(number),
        }
    }

    fn face_named(&mut self, name: &str, others: &[u8]) -> Result<u8, String> {
        // For each one its number, its family and its name.
        let mut present = self.faces.chunks_exact(3);
        let present = present.find(|f| f[2] == name);
        if let Some(number) = present.and_then(|f| f[0].parse().ok()) {
            return Ok(number);
        }
        let mut taken: Vec<u8> = others.to_vec();
        taken.extend(self.faces.chunks(3).filter_map(|f| f[0].parse::<u8>().ok()));
        // Some have a number that the list does not have.
        let more = self.about_columns();
        taken.extend(self.columns.iter().map(|c| c.data[FACE]));
        taken.extend(more.filter_map(|about| about.get(TITLE_FACE)));
        let number = (FIRST_FACE..=u8::MAX).find(|n| !taken.contains(n));
        let number = number.ok_or("the view has too many typefaces")?;
        let family = crate::form_lines::font_family(name);
        let entry = [number.to_string(), family.to_string(), name.to_owned()];
        self.faces.extend(entry);
        Ok(number)
    }

    /// The 46 bytes about each column.
    fn about_columns(&self) -> impl Iterator<Item = &[u8]> {
        let start = match self.rest.len() {
            0 | 1 => 0,
            _ => u16_of(&self.rest, 0),
        };
        let columns = self.rest.get(start..).unwrap_or_default();
        columns
            .chunks_exact(super::COLUMN_2)
            .take(self.columns.len())
    }

    /// Which columns are only sorted when someone clicks on their titles.
    pub(super) fn sorted_on_demand(&self) -> Vec<bool> {
        let count = self.columns.len();
        let Some(rest) = Rest::read(&self.rest, count) else {
            return vec![false; count];
        };
        let look = |(column, more): (&super::Column, &super::layout::MoreAboutColumn)| ColumnLook {
            column: column.data.clone(),
            more: more.optional[MORE].clone(),
            ..ColumnLook::default()
        };
        let looks = self.columns.iter().zip(&rest.columns).map(look);
        looks.map(|l| l.has("sorting on demand")).collect()
    }
}

/// A text behind its size.
pub(super) fn sized(text: &[u8]) -> Result<Vec<u8>, String> {
    let size = u16::try_from(text.len()).map_err(|_| "the title is too long")?;
    Ok([&size.to_le_bytes()[..], text].concat())
}
