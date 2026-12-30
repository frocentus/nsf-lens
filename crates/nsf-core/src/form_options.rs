//! The look and behavior of forms, subforms and pages: what Designer has in the
//! properties of a form.

use crate::color_by_number;
use crate::form_items::{
    computed_image_item, frame_item, frame_text, image_item, image_text, launch_item, launch_text,
    print_font, print_font_text, print_item, print_text, COMPUTED, NONE, NOTHING, PRINT_FONT,
};
use crate::header_area;
use crate::text_styles::{color_number, color_text, parse_color, FontStyle};
use crate::view_options::{is_yes, one_of, value_name, value_of, yes_or_no};
use crate::{DesignKind, ViewOptions};

// Which elements have an option.
const FORM: u8 = 1;
const SUBFORM: u8 = 2;
const PAGE: u8 = 4;
const HELP: u8 = 8;
const WINDOW: u8 = FORM | PAGE;
const PAINTED: u8 = WINDOW | HELP;
const ALL: u8 = FORM | SUBFORM | PAGE | HELP;

/// All options with what they are if the text does not name them, whether the text
/// always has them, and the elements that have them.
const OPTIONS: [(&str, &str, bool, u8); 48] = [
    ("type", "document", true, FORM),
    (DEFAULT, "no", false, FORM),
    (BACKGROUND, "white", true, PAINTED),
    (IMAGE, NONE, false, PAINTED),
    (REPEAT, "tiled", false, PAINTED),
    (OVERRIDE, "yes", false, FORM),
    (IN_DESIGNER, "yes", false, PAINTED),
    (FEW_COLORS, "yes", false, PAINTED),
    (THEME, "as the database", false, WINDOW),
    (MENU, "yes", false, FORM),
    ("search builder", "yes", false, FORM),
    ("insert dialog", "yes", true, SUBFORM),
    ("new form dialog", "no", false, SUBFORM),
    (HIDDEN, "nothing", false, ALL),
    ("inherit values", "no", false, FORM),
    (INHERIT, "no", false, FORM),
    ("open in edit mode", "no", false, FORM),
    (HEADER, NONE, false, FORM),
    (FRAME, NONE, false, WINDOW),
    (LAUNCH, NOTHING, false, FORM),
    ("context pane", "none", false, FORM),
    ("focus on opening", "yes", false, WINDOW),
    ("focus with F6", "yes", false, WINDOW),
    ("automatic refresh", "no", false, FORM),
    ("mail dialog on closing", "no", false, FORM),
    ("automatic saving", "no", false, FORM),
    ("sign documents", "no", false, FORM),
    ("store form in documents", "no", false, FORM),
    ("anonymous", "no", false, FORM),
    ("field exchange", "yes", false, FORM),
    ("field index", "yes", false, FORM | SUBFORM),
    (VERSIONS, "none", false, FORM),
    ("automatic versions", "yes", false, FORM),
    (CONFLICTS, "create", false, FORM),
    (PUBLIC, "no", false, ALL),
    (COPYING, "yes", false, FORM),
    ("form for printing", "no", false, FORM),
    (PRINTED[0], NONE, false, FORM),
    (PRINTED_FONTS[0], PRINT_FONT, false, FORM),
    (PRINTED[1], NONE, false, FORM),
    (PRINTED_FONTS[1], PRINT_FONT, false, FORM),
    (FIRST_PAGE, "yes", false, FORM),
    ("render HTML in Notes", "no", false, ALL),
    ("treat as HTML", "no", false, WINDOW),
    ("HTML for all fields", "no", false, FORM),
    (LINKS[0], "blue", false, WINDOW),
    (LINKS[1], "red", false, WINDOW),
    (LINKS[2], "purple", false, WINDOW),
];
const DEFAULT: &str = "default form";
const BACKGROUND: &str = "background";
const IMAGE: &str = "background image";
const REPEAT: &str = "background repeat";
const OVERRIDE: &str = "background override";
const IN_DESIGNER: &str = "background in Designer";
const FEW_COLORS: &str = "background with 16 colors";
const THEME: &str = "system theme";
const HEADER: &str = "header area";
const FRAME: &str = "open in frame";
const LAUNCH: &str = "launch";
const COPYING: &str = "printing and copying";
/// What is printed above and below each page.
const PRINTED: [&str; 2] = ["print header", "print footer"];
const PRINTED_FONTS: [&str; 2] = ["print header font", "print footer font"];
const FIRST_PAGE: &str = "print header on first page";
/// Options that only mean something if the background has an image.
const OF_IMAGE: [&str; 3] = [REPEAT, IN_DESIGNER, FEW_COLORS];
const MENU: &str = "create menu";
const HIDDEN: &str = "hidden in";
const INHERIT: &str = "inherit document";
const VERSIONS: &str = "versions";
const CONFLICTS: &str = "conflicts";
const PUBLIC: &str = "public access";
/// Colors of links in the order in which they are stored.
const LINKS: [&str; 3] = ["unvisited links", "active links", "visited links"];

/// Options that are a bit in `$Info`, and whether the bit means "no".
const SWITCHES: [(&str, usize, u8, bool); 16] = [
    ("inherit values", 4, 0x01, false),
    ("mail dialog on closing", 4, 0x02, false),
    ("automatic refresh", 4, 0x10, false),
    ("store form in documents", 4, 0x20, false),
    ("open in edit mode", 8, 0x08, false),
    ("automatic versions", 8, 0x40, true),
    ("anonymous", 9, 0x01, false),
    ("field exchange", 9, 0x08, true),
    (IN_DESIGNER, HIDDEN_IMAGE.0, HIDDEN_IMAGE.1, true),
    (FEW_COLORS, HIDDEN_WITH_FEW.0, HIDDEN_WITH_FEW.1, true),
    ("focus on opening", 20, 0x02, true),
    ("sign documents", 20, 0x04, false),
    ("focus with F6", 20, 0x08, true),
    ("render HTML in Notes", 20, 0x10, false),
    ("field index", 20, 0x20, true),
    ("automatic saving", 20, 0x40, false),
];
/// Options with some values, and the bits in `$Info` that they share.
type Choice = (&'static str, usize, u8, &'static [(&'static str, u8)]);
const CHOICES: [Choice; 2] = [
    (
        "type",
        4,
        0x0C,
        &[
            ("document", 0),
            ("response to response", 4),
            ("response", 8),
        ],
    ),
    (
        "context pane",
        8,
        0x30,
        &[("none", 0), ("link", 0x10), ("parent", 0x30)],
    ),
];
/// The bits of versions are in two bytes of `$Info`.
const VERSION_BITS: [(usize, u8); 2] = [(5, 0xC0), (8, 0x80)];
const VERSION_NAMES: [(&str, [u8; 2]); 4] = [
    ("none", [0, 0]),
    ("new become responses", [0x40, 0]),
    ("prior become responses", [0x80, 0]),
    ("new become siblings", [0, 0x80]),
];
/// Bits that hide the image in Designer, and with 16 colors.
const HIDDEN_IMAGE: (usize, u8) = (9, 0x80);
const HIDDEN_WITH_FEW: (usize, u8) = (5, 0x20);
/// The setting for themes is in two bytes too.
const THEME_BITS: [(usize, u8); 2] = [(20, 0x80), (21, 0x01)];
const THEME_NAMES: [(&str, [u8; 2]); 3] = [
    ("as the database", [0, 0]),
    ("yes", [0x80, 0]),
    ("no", [0, 0x01]),
];
/// When something is launched: for new documents, editing and reading.
const LAUNCH_BITS: (usize, u8) = (5, 0x07);
/// `$KeepPrivate`.
/// Whether the header area is as high as its contents.
const LIKE_CONTENTS: (usize, u8) = (20, 0x01);

const COPYING_NAMES: [(&str, u8); 2] = [("no", b'1'), ("only send again", b'2')];
/// The letter in `$HFFlags` for no header on the first page.
const NOT_ON_FIRST: char = '1';
/// What a new document gets of the selected one, in `$Info`.
const INHERITS: (usize, u8) = (8, 0x07);
const INHERIT_NAMES: [(&str, u8); 3] = [("link", 1), ("rich text", 3), ("collapsed", 7)];
/// Letters in `$Flags`, or for `true` in `$WebFlags`, and whether they mean "no".
const LETTERS: [(&str, bool, char, bool); 6] = [
    ("search builder", false, 'D', true),
    ("insert dialog", false, 'A', false),
    ("new form dialog", false, 'N', false),
    ("form for printing", false, '?', false),
    ("treat as HTML", true, 'H', false),
    ("HTML for all fields", true, 'F', false),
];
const NOT_IN_MENU: char = 'C';
const OTHER_DIALOG: char = 'H';
const PLACES: [(&str, char); 3] = [("web", 'w'), ("Notes", 'n'), ("mobile", '1')];
/// `$ConflictAction` and `$BackgroundRepeat`.
const CONFLICT_NAMES: [(&str, u8); 4] = [
    ("create", b'0'),
    ("merge", b'1'),
    ("do not create", b'2'),
    ("merge and do not create", b'3'),
];
const REPEAT_NAMES: [(&str, u8); 6] = [
    ("once", b'1'),
    ("vertically", b'2'),
    ("horizontally", b'3'),
    ("tiled", b'4'),
    ("size to fit", b'5'),
    ("centered", b'6'),
];

/// The number of the background for old versions, and the color that counts.
const OLD_BACKGROUND: usize = 2;
const BACKGROUND_COLOR: usize = 12;
const NAME_SIZE: usize = 10;
const INFO_SIZE: usize = 24;
const LINK_SIZE: usize = 38;
const FIRST_LINK: usize = 4;
/// The most bytes in the name of a field.
const MOST_NAME: usize = 64;
// How a color is stored.
const IS_EXACT: u8 = 1;
const NO_COLOR: u8 = 4;
const SYSTEM: u8 = 8;
const UNKNOWN: &str = ViewOptions::UNKNOWN;
/// The usual colors of links.
const USUAL_LINKS: [[u8; 3]; 3] = [[0, 0, 0xFF], [0xFF, 0, 0], [0x80, 0, 0x80]];

/// The look and behavior of a form, subform or page, as Notes stores them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormOptions {
    kind: u8,
    /// Whether documents without a form of their own are shown with this one. The
    /// database knows it, not the form: see [`crate::Database::is_default`].
    pub is_default: bool,
    /// The item `$Info`.
    pub info: Vec<u8>,
    /// The items `$Flags` and `$WebFlags`.
    pub flags: String,
    pub web_flags: String,
    /// The items `$ConflictAction` and `$BackgroundRepeat`.
    pub conflicts: String,
    pub repeat: String,
    /// Whether the items `$NoBackgroundOverride` and `$PublicAccess` are set.
    pub no_override: bool,
    pub public_access: bool,
    /// The contents of the record with the colors of links in `$HTMLCode`, or nothing.
    pub links: Vec<u8>,
    /// The items `$BackgroundR5`, and whether there is an image for version 4.
    pub image: Vec<u8>,
    pub has_old_image: bool,
    /// The item `$RegionFrameset`, which has the look of the header area.
    pub header_area: Vec<u8>,
    /// The items `$AutoLaunch` and `$FrameInfo`.
    pub launch: Vec<u8>,
    pub frame: Vec<String>,
    /// The items `$Header`, `$Footer`, `$HFFlags` and `$KeepPrivate`.
    pub printed: [Vec<u8>; 2],
    pub print_flags: String,
    pub keep_private: String,
}

fn color_at(bytes: &[u8]) -> Option<String> {
    let number = u16::from_le_bytes([*bytes.first()?, *bytes.get(1)?]);
    value_of_color(bytes.get(2..)?, Some(number))
}

/// The name of a stored color. Those without a number are always exact.
fn value_of_color(bytes: &[u8], number: Option<u16>) -> Option<String> {
    let flags = *bytes.first()?;
    let exact = bytes.get(2..5)?;
    Some(match flags {
        _ if flags & NO_COLOR != 0 => "none".into(),
        _ if flags & SYSTEM != 0 => color_text(None),
        _ if flags & IS_EXACT != 0 => color_text(Some([exact[0], exact[1], exact[2]])),
        _ => color_text(Some(color_by_number(number?)?)),
    })
}

/// The number of a color, and how it is stored.
fn stored_color(value: &str) -> Result<(u8, [u8; 6]), String> {
    if value == "none" {
        return Ok((1, [IS_EXACT | NO_COLOR, 0, 0xFF, 0xFF, 0xFF, 0]));
    }
    let color = parse_color(value)
        .ok_or_else(|| format!("'{value}' is no color; write one as #ffcc00, or a name as blue"))?;
    Ok(match color {
        Some([r, g, b]) => (color_number([r, g, b]).0, [IS_EXACT, 0, r, g, b, 0]),
        None => (0, [IS_EXACT | SYSTEM, 0, 0, 0, 0, 0]),
    })
}

impl FormOptions {
    /// Those of an element of this kind with this `$Info`. `None` if it has no
    /// options, or if they have another layout.
    pub(crate) fn new(kind: DesignKind, info: &[u8]) -> Option<Self> {
        let kind = match kind {
            DesignKind::Form => FORM,
            DesignKind::Subform => SUBFORM,
            DesignKind::Page => PAGE,
            DesignKind::Help => HELP,
            _ => return None,
        };
        let name = usize::from(u16::from_le_bytes([
            *info.get(NAME_SIZE)?,
            *info.get(NAME_SIZE + 1)?,
        ]));
        (info.len() >= INFO_SIZE + name).then(|| FormOptions {
            kind,
            is_default: false,
            info: info.to_vec(),
            flags: String::new(),
            web_flags: String::new(),
            conflicts: String::new(),
            repeat: String::new(),
            no_override: false,
            public_access: false,
            links: Vec::new(),
            image: Vec::new(),
            has_old_image: false,
            header_area: Vec::new(),
            launch: Vec::new(),
            frame: Vec::new(),
            printed: [Vec::new(), Vec::new()],
            print_flags: String::new(),
            keep_private: String::new(),
        })
    }

    /// The name of the image in the background, where [`FormOptions::COMPUTED`] stands
    /// for a formula.
    pub const IMAGE: &'static str = IMAGE;
    pub const COMPUTED: &'static str = COMPUTED;
    /// The look of the header area, what it is without one, and that of a new one.
    pub const HEADER: &'static str = HEADER;
    pub const NO_HEADER: &'static str = NONE;
    pub const NEW_HEADER: &'static str = header_area::USUAL;
    /// Tells whether this is the default form of the database.
    pub const DEFAULT: &'static str = DEFAULT;

    /// Let a compiled formula select the image in the background.
    ///
    /// Returns what is wrong if this element cannot have one.
    pub fn set_image_formula(&mut self, formula: &[u8]) -> Result<(), String> {
        if self.get(IMAGE).is_none() {
            return Err(format!("'{IMAGE}' is no option of a {}", self.heading()));
        }
        self.put_image(computed_image_item(formula)?);
        Ok(())
    }

    fn put_image(&mut self, item: Vec<u8>) {
        if !self.has_image() || item.is_empty() {
            // What a form without an image has here means nothing.
            self.repeat.clear();
            self.put(HIDDEN_IMAGE.0, HIDDEN_IMAGE.1, 0);
            self.put(HIDDEN_WITH_FEW.0, HIDDEN_WITH_FEW.1, 0);
        }
        self.image = item;
        self.has_old_image = false;
    }

    fn has_image(&self) -> bool {
        !self.image.is_empty() || self.has_old_image
    }

    /// The name of the section with the options.
    pub fn heading(&self) -> &'static str {
        match self.kind {
            FORM => "form",
            SUBFORM => "subform",
            HELP => "help",
            _ => "page",
        }
    }

    fn all(&self) -> impl Iterator<Item = &'static (&'static str, &'static str, bool, u8)> {
        let kind = self.kind;
        OPTIONS.iter().filter(move |o| o.3 & kind != 0)
    }

    /// The names of all options with their values if nothing else is given.
    pub fn defaults(&self) -> impl Iterator<Item = (&'static str, &'static str)> {
        self.all().map(|o| (o.0, o.1))
    }

    /// One line for each option that is different from the usual, and for the most
    /// important ones.
    pub fn text(&self) -> String {
        let lines = self.all().filter_map(|(name, usual, always, _)| {
            let value = self.get(name)?;
            (*always || value != *usual).then(|| format!("{name}: {value}\n"))
        });
        lines.collect()
    }

    /// The value of an option, as the text shows it. `None` if this element has no
    /// option with this name.
    pub fn get(&self, name: &str) -> Option<String> {
        let (_, usual, _, _) = self.all().find(|o| o.0 == name)?;
        Some(self.stored(name).unwrap_or_else(|| (*usual).to_owned()))
    }

    /// `None` if it is as usual.
    fn stored(&self, name: &str) -> Option<String> {
        if OF_IMAGE.contains(&name) && !self.has_image() {
            return None;
        }
        if let Some((_, at, bit, inverted)) = SWITCHES.iter().find(|s| s.0 == name) {
            return Some(yes_or_no((self.info[*at] & bit != 0) != *inverted));
        }
        if let Some((_, at, mask, values)) = CHOICES.iter().find(|c| c.0 == name) {
            return Some(value_name(values, self.info[*at] & mask));
        }
        if let Some((_, is_web, letter, inverted)) = LETTERS.iter().find(|l| l.0 == name) {
            let letters = if *is_web {
                &self.web_flags
            } else {
                &self.flags
            };
            return Some(yes_or_no(letters.contains(*letter) != *inverted));
        }
        if let Some(i) = LINKS.iter().position(|l| *l == name) {
            return value_of_color(self.links.get(FIRST_LINK + 6 * i..)?, None);
        }
        let letter = |names: &[(&str, u8)], value: &str| match value.as_bytes() {
            [] => None,
            [letter] => Some(value_name(names, *letter)),
            _ => Some(UNKNOWN.to_owned()),
        };
        if let Some(i) = PRINTED.iter().position(|p| *p == name) {
            let item = &self.printed[i];
            return (!item.is_empty()).then(|| print_text(item));
        }
        if let Some(i) = PRINTED_FONTS.iter().position(|p| *p == name) {
            return print_font_text(&self.printed[i]);
        }
        match name {
            DEFAULT => Some(yes_or_no(self.is_default)),
            BACKGROUND => color_at(&self.info[BACKGROUND_COLOR..]),
            IMAGE => self.has_image().then(|| image_text(&self.image)),
            HEADER => (!self.header_area.is_empty()).then(|| {
                let (at, bit) = LIKE_CONTENTS;
                header_area::text(&self.header_area, self.info[at] & bit != 0)
            }),
            FRAME => (!self.frame.is_empty()).then(|| frame_text(&self.frame)),
            LAUNCH => (!self.launch.is_empty()).then(|| launch_text(&self.launch)),
            COPYING => letter(&COPYING_NAMES, &self.keep_private),
            FIRST_PAGE => Some(yes_or_no(!self.print_flags.contains(NOT_ON_FIRST))),
            THEME => {
                let bits = THEME_BITS.map(|(at, mask)| self.info[at] & mask);
                let found = THEME_NAMES.iter().find(|t| t.1 == bits);
                Some(found.map_or(UNKNOWN, |t| t.0).to_owned())
            }
            REPEAT => letter(&REPEAT_NAMES, &self.repeat),
            CONFLICTS => letter(&CONFLICT_NAMES, &self.conflicts),
            OVERRIDE => Some(yes_or_no(!self.no_override)),
            PUBLIC => Some(yes_or_no(self.public_access)),
            MENU if self.flags.contains(NOT_IN_MENU) => Some("no".into()),
            MENU if self.flags.contains(OTHER_DIALOG) => Some("other dialog".into()),
            HIDDEN => {
                let places = PLACES.iter().filter(|p| self.flags.contains(p.1));
                let places: Vec<&str> = places.map(|p| p.0).collect();
                (!places.is_empty()).then(|| places.join(", "))
            }
            VERSIONS => {
                let bits = VERSION_BITS.map(|(at, mask)| self.info[at] & mask);
                let found = VERSION_NAMES.iter().find(|v| v.1 == bits);
                Some(found.map_or(UNKNOWN, |v| v.0).to_owned())
            }
            INHERIT => match self.info[INHERITS.0] & INHERITS.1 {
                0 => None,
                how => Some(match value_name(&INHERIT_NAMES, how) {
                    how if how == UNKNOWN => how,
                    how => format!("{how} in {}", self.inherited_field()),
                }),
            },
            _ => None,
        }
    }

    /// The field that gets the selected document.
    fn inherited_field(&self) -> String {
        let size = usize::from(self.info[NAME_SIZE]);
        crate::decode_lmbcs(&self.info[INFO_SIZE..INFO_SIZE + size])
    }

    fn put(&mut self, at: usize, mask: u8, value: u8) {
        self.info[at] = self.info[at] & !mask | value & mask;
    }

    /// Give an option another value. What already means the same stays as it is.
    ///
    /// Returns what is wrong if there is no such option or value.
    pub fn set(&mut self, name: &str, value: &str) -> Result<(), String> {
        let before = self.clone();
        let result = self.change(name, value.trim());
        if result.is_err() || self.get(name) == before.get(name) {
            *self = before;
        }
        result
    }

    fn change(&mut self, name: &str, value: &str) -> Result<(), String> {
        let Some(present) = self.get(name) else {
            return Err(format!("'{name}' is no option of a {}", self.heading()));
        };
        if present == value {
            return Ok(());
        }
        if OF_IMAGE.contains(&name) && !self.has_image() {
            return Err(format!(
                "there is no image in the background; add one with '{IMAGE}'"
            ));
        }
        let set_letter = |letters: &mut String, letter: char, on: bool| {
            letters.retain(|l| l != letter);
            if on {
                letters.insert(0, letter);
            }
        };
        if let Some((_, at, bit, inverted)) = SWITCHES.iter().find(|s| s.0 == name) {
            let on = is_yes(value)? != *inverted;
            self.put(*at, *bit, if on { *bit } else { 0 });
        } else if let Some((_, at, mask, values)) = CHOICES.iter().find(|c| c.0 == name) {
            self.put(*at, *mask, value_of(values, value)?);
        } else if let Some((_, is_web, letter, inverted)) = LETTERS.iter().find(|l| l.0 == name) {
            let on = is_yes(value)? != *inverted;
            let letters = match is_web {
                true => &mut self.web_flags,
                false => &mut self.flags,
            };
            set_letter(letters, *letter, on);
        } else if let Some(i) = LINKS.iter().position(|l| *l == name) {
            let (_, color) = stored_color(value)?;
            if self.links.len() < LINK_SIZE {
                self.links = vec![0; LINK_SIZE];
                for (i, [r, g, b]) in USUAL_LINKS.into_iter().enumerate() {
                    let at = FIRST_LINK + 6 * i;
                    self.links[at..at + 6].copy_from_slice(&[IS_EXACT, 0, r, g, b, 0]);
                }
            }
            let at = FIRST_LINK + 6 * i;
            self.links[at..at + 6].copy_from_slice(&color);
        } else {
            self.change_other(name, value)?;
        }
        Ok(())
    }

    fn change_other(&mut self, name: &str, value: &str) -> Result<(), String> {
        let letter = |names: &[(&str, u8)], usual: &str| -> Result<String, String> {
            let letter = char::from(value_of(names, value)?).to_string();
            Ok(if value == usual {
                String::new()
            } else {
                letter
            })
        };
        if let Some(i) = PRINTED.iter().position(|p| *p == name) {
            self.printed[i] = print_item(value, &self.printed[i])?;
            return Ok(());
        }
        if let Some(i) = PRINTED_FONTS.iter().position(|p| *p == name) {
            if self.printed[i].is_empty() {
                return Err(format!("there is no '{}'", PRINTED[i]));
            }
            return print_font(&FontStyle::parse(value)?, &mut self.printed[i]);
        }
        match name {
            DEFAULT => self.is_default = is_yes(value)?,
            IMAGE => {
                let item = image_item(value)?;
                self.put_image(item);
            }
            HEADER => {
                let (item, is_like_contents) = header_area::item(value, &self.header_area)?;
                self.header_area = item;
                let (at, bit) = LIKE_CONTENTS;
                self.put(at, bit, if is_like_contents { bit } else { 0 });
            }
            FRAME => self.frame = frame_item(value)?,
            LAUNCH => {
                let (item, when) = launch_item(value)?;
                self.launch = item;
                self.put(LAUNCH_BITS.0, LAUNCH_BITS.1, when);
            }
            COPYING if value == "yes" => self.keep_private.clear(),
            COPYING => {
                let names = COPYING_NAMES.iter();
                let found = names.clone().find(|c| c.0 == value);
                let all = ["yes"].into_iter().chain(names.map(|c| c.0));
                let (_, letter) = found.ok_or_else(|| one_of(all))?;
                self.keep_private = char::from(*letter).to_string();
            }
            FIRST_PAGE => {
                let on = is_yes(value)?;
                self.print_flags.retain(|l| l != NOT_ON_FIRST);
                self.print_flags.extend((!on).then_some(NOT_ON_FIRST));
            }
            THEME => {
                let found = THEME_NAMES.iter().find(|t| t.0 == value);
                let (_, bits) = found.ok_or_else(|| one_of(THEME_NAMES.iter().map(|t| t.0)))?;
                for ((at, mask), bits) in THEME_BITS.into_iter().zip(bits) {
                    self.put(at, mask, *bits);
                }
            }
            BACKGROUND => {
                let (number, color) = stored_color(value)?;
                for at in [OLD_BACKGROUND, BACKGROUND_COLOR] {
                    self.info[at..at + 2].copy_from_slice(&[number, 0]);
                }
                let at = BACKGROUND_COLOR + 2;
                self.info[at..at + 6].copy_from_slice(&color);
            }
            REPEAT => self.repeat = letter(&REPEAT_NAMES, "tiled")?,
            CONFLICTS => self.conflicts = letter(&CONFLICT_NAMES, "create")?,
            OVERRIDE => self.no_override = !is_yes(value)?,
            PUBLIC => self.public_access = is_yes(value)?,
            MENU => {
                let new = match value {
                    "yes" => None,
                    "no" => Some(NOT_IN_MENU),
                    "other dialog" => Some(OTHER_DIALOG),
                    _ => return Err(one_of(["yes", "no", "other dialog"].into_iter())),
                };
                self.flags.retain(|l| l != NOT_IN_MENU && l != OTHER_DIALOG);
                self.flags.extend(new);
            }
            HIDDEN => {
                let names = value.split(',').map(str::trim);
                let names: Vec<&str> = names.filter(|_| value != "nothing").collect();
                if names.iter().any(|n| !PLACES.iter().any(|p| p.0 == *n)) {
                    let places = PLACES.iter().map(|p| p.0);
                    let detail = one_of(std::iter::once("nothing").chain(places));
                    return Err(detail + "; or several, as in web, mobile");
                }
                for (place, letter) in PLACES {
                    let is_hidden = names.contains(&place);
                    if is_hidden != self.flags.contains(letter) {
                        self.flags.retain(|l| l != letter);
                        self.flags.extend(is_hidden.then_some(letter));
                    }
                }
            }
            VERSIONS => {
                let found = VERSION_NAMES.iter().find(|v| v.0 == value);
                let (_, bits) = found.ok_or_else(|| one_of(VERSION_NAMES.iter().map(|v| v.0)))?;
                for ((at, mask), bits) in VERSION_BITS.into_iter().zip(bits) {
                    self.put(at, mask, *bits);
                }
            }
            INHERIT => {
                let (how, field) = match value.split_once(" in ") {
                    _ if value == "no" => (0, ""),
                    Some((how, field)) => (value_of(&INHERIT_NAMES, how)?, field.trim()),
                    None => {
                        let detail = "this is 'no', or how and in which field: link in Body, \
                                      rich text in Body or collapsed in Body";
                        return Err(detail.into());
                    }
                };
                let field_bytes = crate::encode_lmbcs(field);
                let is_name = !field.is_empty() && !field.contains(char::is_whitespace);
                if how != 0 && !is_name || field_bytes.len() > MOST_NAME {
                    return Err(format!("'{field}' is no name of a field"));
                }
                self.put(INHERITS.0, INHERITS.1, how);
                self.info.truncate(INFO_SIZE);
                self.info.extend(&field_bytes);
                self.info[NAME_SIZE] = field_bytes.len() as u8;
                self.info[NAME_SIZE + 1] = 0;
                self.info[1] = self.info.len() as u8;
            }
            _ => return Err(format!("'{name}' cannot be changed")),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INFO: [u8; 24] = [
        0x86, 0x18, 1, 0, 0x80, 0, 0, 0, 0, 0x80, 0, 0, 1, 0, 1, 0, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0, 0,
    ];

    fn plain(kind: DesignKind) -> FormOptions {
        FormOptions::new(kind, &INFO).unwrap()
    }

    #[test]
    fn options_have_the_places_that_notes_uses() {
        // What Notes 14.5 makes of the same options.
        type Case = (&'static str, &'static str, &'static [(usize, u8)]);
        let cases: [Case; 18] = [
            ("type", "response", &[(4, 0x88)]),
            ("type", "response to response", &[(4, 0x84)]),
            ("inherit values", "yes", &[(4, 0x81)]),
            ("mail dialog on closing", "yes", &[(4, 0x82)]),
            ("automatic refresh", "yes", &[(4, 0x90)]),
            ("store form in documents", "yes", &[(4, 0xA0)]),
            ("versions", "new become responses", &[(5, 0x40)]),
            ("versions", "prior become responses", &[(5, 0x80)]),
            ("versions", "new become siblings", &[(8, 0x80)]),
            ("automatic versions", "no", &[(8, 0x40)]),
            ("open in edit mode", "yes", &[(8, 0x08)]),
            ("context pane", "parent", &[(8, 0x30)]),
            ("anonymous", "yes", &[(9, 0x81)]),
            ("field exchange", "no", &[(9, 0x88)]),
            ("focus on opening", "no", &[(20, 0x02)]),
            ("automatic saving", "yes", &[(20, 0x40)]),
            (
                "background",
                "#123456",
                &[(2, 0xE7), (12, 0xE7), (16, 0x12), (17, 0x34), (18, 0x56)],
            ),
            ("background", "none", &[(14, 5)]),
        ];
        for (name, value, bytes) in cases {
            let mut options = plain(DesignKind::Form);
            options.set(name, value).unwrap();
            let mut expected = INFO;
            for (at, byte) in bytes {
                expected[*at] = *byte;
            }
            assert_eq!(options.info, expected, "{name}: {value}");
            assert_eq!(options.get(name).as_deref(), Some(value));
            let usual = plain(DesignKind::Form).get(name).unwrap();
            options.set(name, &usual).unwrap();
            assert_eq!(options, plain(DesignKind::Form), "{name}: {usual}");
        }
        let mut options = plain(DesignKind::Form);
        options
            .set("inherit document", "collapsed in Body")
            .unwrap();
        assert_eq!(
            options.info[..12],
            [0x86, 28, 1, 0, 0x80, 0, 0, 0, 7, 0x80, 4, 0]
        );
        assert_eq!(options.info[24..], *b"Body");
        options.set("inherit document", "no").unwrap();
        assert_eq!(options.info, INFO);
    }

    #[test]
    fn options_can_be_letters_and_items() {
        let mut options = plain(DesignKind::Form);
        options.flags = "CD".into();
        assert!(options
            .text()
            .contains("create menu: no\nsearch builder: no\n"));
        for (name, value) in [
            ("create menu", "other dialog"),
            ("search builder", "yes"),
            ("hidden in", "web, mobile"),
            ("conflicts", "merge"),
            ("HTML for all fields", "yes"),
            ("active links", "#123456"),
        ] {
            options.set(name, value).unwrap();
            assert_eq!(options.get(name).as_deref(), Some(value));
        }
        assert_eq!((&options.flags[..], &options.web_flags[..]), ("Hw1", "F"));
        assert_eq!(options.conflicts, "1");
        let links = "00000000010000 00ff00 010012345600 010080008000";
        let hex: String = options.links[..22]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(hex, links.replace(' ', ""));
    }

    #[test]
    fn each_kind_has_options_of_its_own() {
        assert_eq!(
            plain(DesignKind::Form).text(),
            "type: document\nbackground: white\n"
        );
        assert_eq!(plain(DesignKind::Page).text(), "background: white\n");
        assert_eq!(plain(DesignKind::Subform).text(), "insert dialog: no\n");
        assert_eq!(FormOptions::new(DesignKind::View, &INFO), None);
        assert_eq!(FormOptions::new(DesignKind::Form, &INFO[..20]), None);
        let mut page = plain(DesignKind::Page);
        assert!(page.set("launch", "URL").is_err());
        let error = page.set("type", "response").unwrap_err();
        assert_eq!(error, "'type' is no option of a page");
        assert!(page.set("background repeat", "once").is_err());
        page.set("background image", "\"a.gif\"").unwrap();
        page.set("background repeat", "once").unwrap();
        assert_eq!(
            page.text(),
            "background: white\nbackground image: \"a.gif\"\nbackground repeat: once\n"
        );
    }

    #[test]
    fn items_are_those_of_designer() {
        let mut form = plain(DesignKind::Form);
        for (name, value) in [
            ("background image", "\"bild.gif\""),
            ("system theme", "no"),
            ("open in frame", "\"Content\" in \"Main|m\""),
            ("launch", "first attachment"),
            ("printing and copying", "no"),
            ("form for printing", "yes"),
            ("print header", "\"Nur Kopf\""),
            ("print header font", "Curlz MT 9"),
            ("print footer", "\"Seite &P\""),
            ("print footer font", "monospace 8, bold"),
            ("print header on first page", "no"),
        ] {
            form.set(name, value).unwrap();
            assert_eq!(form.get(name).as_deref(), Some(value));
        }
        assert_eq!((form.info[5], form.info[9], form.info[21]), (4, 0, 1));
        assert_eq!(form.frame, ["Main|m", "Content"]);
        assert_eq!((&form.keep_private[..], &form.print_flags[..]), ("1", "1"));
        assert_eq!(form.flags, "?");
        let hex = |data: &[u8]| -> String { data.iter().map(|b| format!("{b:02X}")).collect() };
        let zeros = |n: usize| "00".repeat(n);
        assert_eq!(
            hex(&form.image),
            [
                "DD0601009900",
                "99001C000000",
                &zeros(18),
                "01000000",
                "7D001C000000",
                &zeros(22),
                "F6FF2A0000000000030013000800",
                &zeros(20),
                "62696C642E676966",
                "DE0601009900",
            ]
            .concat()
        );
        let launch = "BFFF320008000000040000000400000000000000020000".to_owned() + &zeros(27);
        assert_eq!(hex(&form.launch), launch);
        let name = "Default Monospace";
        let footer = [
            "8EFF340000",
            &hex(name.as_bytes()),
            &zeros(32 - name.len()),
            "000100080800",
            &hex(b"Seite &P"),
            "00",
        ];
        assert_eq!(hex(&form.printed[1]), footer.concat());
        assert_eq!(form.printed[0].len(), 52);
        assert_eq!(form.printed[0][37..41], [0, 0, 0, 9]);

        form.set("launch", "first OLE object").unwrap();
        assert_eq!((form.info[5], form.launch[4], form.launch[8]), (7, 2, 0x27));
        // The font stays with another text.
        form.set("print footer", "\"&P\"").unwrap();
        let font = form.get("print footer font").unwrap();
        assert_eq!(font, "monospace 8, bold");
        for name in ["background image", "print header", "print footer", "launch"] {
            let usual = plain(DesignKind::Form).get(name).unwrap();
            form.set(name, &usual).unwrap();
        }
        assert_eq!(form.info[5], 0);
        assert!(form.image.is_empty() && form.launch.is_empty());
        assert_eq!(form.printed, [vec![], vec![]]);
    }

    #[test]
    fn wrong_values_are_refused() {
        let mut options = plain(DesignKind::Form);
        for (name, value) in [
            ("type", "reply"),
            ("background", "blu"),
            ("anonymous", "maybe"),
            ("inherit document", "yes"),
            ("inherit document", "link in "),
            ("inherit document", "link in My Field"),
            ("hidden in", "web, print"),
            ("versions", "some"),
            ("conflicts", "unknown"),
            ("background image", "logo.gif"),
            ("background image", "embedded"),
            ("background with 16 colors", "no"),
            ("open in frame", "\"Content\""),
            ("open in frame", "Content in Main"),
            ("launch", "attachment"),
            ("printing and copying", "maybe"),
            ("system theme", "always"),
            ("print header", "Page &P"),
            ("print header", "\"\""),
            ("print header font", "Arial 10"),
        ] {
            assert!(options.set(name, value).is_err(), "{name}: {value}");
        }
        assert_eq!(options, plain(DesignKind::Form));
    }
}
