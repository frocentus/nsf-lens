//! The properties of a database: what Notes and Designer have in the dialog
//! "Application Properties".
//!
//! They are in the note with the icon, mostly as letters in `$Flags`, and as bits in the
//! header of the file. Where a property is in both, the letter counts here, as in the DXL
//! export of Notes.

use std::collections::BTreeMap;

use crate::agent_steps::{quoted, take_quoted};
use crate::view_options::{is_yes, one_of, yes_or_no};
use crate::{decode_lmbcs, encode_lmbcs};

/// All properties with what they are if the text does not name them, and whether the text
/// always has them.
const PROPERTIES: [(&str, &str, bool); 61] = [
    (TITLE, "", true),
    (CATEGORIES, "", false),
    (TYPE, STANDARD, false),
    (TEMPLATE, "", false),
    ("advanced template", "no", false),
    ("single copy template", "no", false),
    ("copy profile documents", "no", false),
    (INHERITS, "", false),
    ("refresh design on admin server only", "no", false),
    (NOTES, LAST_VIEW, true),
    (RESTORE, "no", false),
    (ABOUT, FIRST_TIME, false),
    (PREVIEW, "bottom", false),
    (XPAGES_ON_SERVER, "no", false),
    (BROWSERS, AS_NOTES, true),
    ("open by URL", "yes", false),
    ("SSL required", "no", false),
    ("JavaScript in pages", "yes", false),
    ("enhanced HTML", "no", false),
    ("Client Application Access", "yes", false),
    (DATA_SERVICE, DATA_SERVICE_FOR[0], false),
    (THEME, "", false),
    ("operating system theme", "no", false),
    ("list in catalog", "yes", false),
    ("show in open dialog", "yes", false),
    ("multi-database index", "no", false),
    ("background agents", "yes", false),
    ("stored forms", "yes", false),
    ("images last", "no", false),
    ("document locking", "no", false),
    ("design locking", "no", false),
    ("external connections", "no", false),
    ("export of views", "yes", false),
    ("multilingual", "no", false),
    (LANGUAGE, "", false),
    (SORT_ORDER, "", false),
    ("Unicode sorting", "no", false),
    ("unread marks", "yes", false),
    ("modified documents unread", "yes", false),
    (REPLICATE_UNREAD, "never", false),
    ("soft deletions", "no", false),
    (EXPIRE, "48 hours", false),
    ("transaction logging", "yes", false),
    ("overwrite free space", "yes", false),
    ("last access times", "no", false),
    ("response hierarchy", "yes", false),
    ("response thread history", "no", false),
    ("track replies and forwards", "no", false),
    ("optimized document table", "no", false),
    ("headline monitoring", "yes", false),
    ("simple search", "yes", false),
    ("Solr search", "no", false),
    ("automatic view updates", "yes", false),
    ("out of office service", "no", false),
    (MORE_FIELDS, "yes", false),
    (LIMITS[0], UNLIMITED, false),
    (LIMITS[1], UNLIMITED, false),
    ("compress design", "no", false),
    ("compress documents", "no", false),
    ("LZ1 for attachments", "no", false),
    ("DAOS", "no", false),
];
const TITLE: &str = "title";
const CATEGORIES: &str = "categories";
const TYPE: &str = "type";
const TEMPLATE: &str = "template name";
const INHERITS: &str = "inherits from template";
const NOTES: &str = "open in Notes";
const RESTORE: &str = "restore last view";
const ABOUT: &str = "about document";
const PREVIEW: &str = "preview pane";
const BROWSERS: &str = "open in browsers";
const XPAGES_ON_SERVER: &str = "XPages run on the server";
const DATA_SERVICE: &str = "Domino data service";
const THEME: &str = "theme for XPages";
const LANGUAGE: &str = "default language";
const SORT_ORDER: &str = "default sort order";
const REPLICATE_UNREAD: &str = "replicate unread marks";
const SOFT_DELETIONS: &str = "soft deletions";
const EXPIRE: &str = "undelete within";
const MORE_FIELDS: &str = "more fields";
const LIMITS: [&str; 2] = ["entries in $Revisions", "entries in $UpdatedBy"];
const COMPRESSION: &str = "LZ1 for attachments";

const STANDARD: &str = "standard";
const LAST_VIEW: &str = "last view";
const AS_NOTES: &str = "as in Notes";
const UNLIMITED: &str = "unlimited";
const FIRST_TIME: &str = "first time";
const ABOUT_ITSELF: &str = "about document";
const FIRST_LINK: &str = "first link of the about document";
const FIRST_FILE: &str = "first attachment of the about document";
const LINK: &str = "a chosen document";
const OWN_WINDOW: &str = " in a window of its own";
/// What Notes opens if a navigator is chosen, but has no name.
const FOLDERS: &str = "Folders";

/// Where a property with "yes" or "no" is.
struct Switch {
    name: &'static str,
    /// In `$Flags`.
    letter: Option<char>,
    /// The byte of the options in the file header, and the bit.
    bit: Option<(usize, u8)>,
    /// Whether the letter and the bit mean "no".
    inverted: bool,
}

const fn switch(
    name: &'static str,
    letter: Option<char>,
    bit: Option<(usize, u8)>,
    inverted: bool,
) -> Switch {
    Switch {
        name,
        letter,
        bit,
        inverted,
    }
}

const SWITCHES: [Switch; 35] = [
    switch("copy profile documents", Some('G'), None, false),
    switch(
        "refresh design on admin server only",
        Some('e'),
        Some((8, 0x08)),
        false,
    ),
    switch(RESTORE, Some('K'), None, false),
    switch("open by URL", Some('8'), Some((7, 0x80)), true),
    switch("SSL required", Some('X'), Some((6, 0x04)), false),
    switch("JavaScript in pages", Some('J'), Some((6, 0x08)), false),
    switch("operating system theme", Some('I'), None, false),
    switch("stored forms", Some('f'), None, true),
    switch("images last", Some('i'), None, false),
    switch("document locking", Some('5'), Some((3, 0x40)), false),
    switch("design locking", Some('6'), Some((3, 0x80)), false),
    switch("external connections", Some('C'), Some((7, 0x08)), false),
    switch("multilingual", Some('M'), Some((6, 0x10)), false),
    switch("unread marks", Some('z'), Some((4, 0x20)), true),
    switch(SOFT_DELETIONS, Some('4'), Some((6, 0x02)), false),
    switch("transaction logging", None, Some((5, 0x20)), true),
    switch("overwrite free space", None, Some((4, 0x10)), true),
    switch("last access times", Some('3'), Some((5, 0x10)), false),
    switch("response hierarchy", Some('1'), Some((4, 0x80)), true),
    switch("response thread history", Some('H'), Some((9, 0x08)), false),
    switch(
        "optimized document table",
        Some('2'),
        Some((5, 0x08)),
        false,
    ),
    switch("headline monitoring", None, Some((5, 0x40)), true),
    switch("simple search", None, Some((9, 0x10)), true),
    switch("Solr search", None, Some((12, 0x20)), false),
    switch("automatic view updates", Some('0'), Some((10, 0x08)), true),
    switch("out of office service", Some('O'), Some((9, 0x04)), false),
    switch(MORE_FIELDS, Some('7'), Some((6, 0x40)), false),
    switch("compress design", Some('q'), Some((10, 0x01)), false),
    switch("compress documents", Some('N'), Some((10, 0x04)), false),
    switch(COMPRESSION, Some('Z'), Some((8, 0x02)), false),
    // In the flags for replication, which are in front of the options.
    switch("list in catalog", None, Some((OF_REPLICATION, 0x40)), true),
    switch(
        "modified documents unread",
        None,
        Some((OF_REPLICATION, 0x08)),
        true,
    ),
    switch(
        "background agents",
        None,
        Some((OF_REPLICATION + 1, 0x08)),
        true,
    ),
    switch(
        "show in open dialog",
        None,
        Some((OF_REPLICATION + 1, 0x04)),
        true,
    ),
    switch(
        "multi-database index",
        None,
        Some((OF_REPLICATION + 1, 0x20)),
        false,
    ),
];
/// Properties that are the letter `1` or another text in an item of their own, and whether
/// that means "no".
const OWN_ITEMS: [(&str, &str, &str, bool); 5] = [
    (XPAGES_ON_SERVER, "$LaunchXPageRunOnServer", "1", false),
    ("enhanced HTML", "$AllowPost8HTML", "1", false),
    ("Client Application Access", "$DisallowOpenInNBP", "1", true),
    ("export of views", "$DisableExport", "1", true),
    ("Unicode sorting", "$CollationType", "@UCA", false),
];
const DAOS: (&str, usize, u8) = ("$Daos", 10, 0x02);
/// The kinds of databases, their letters and bits.
const TYPES: [(&str, Option<char>, (usize, u8)); 10] = [
    ("library", Some('g'), (0, 0x10)),
    ("directory", Some('b'), (1, 0x80)),
    ("light directory", Some('B'), (3, 0x01)),
    ("personal journal", Some('j'), (1, 0x08)),
    ("multi-database search", Some('m'), (2, 0x01)),
    ("portfolio", Some('u'), (2, 0x08)),
    ("mail file", Some('r'), (7, 0x20)),
    ("mailbox", Some('A'), (6, 0x20)),
    ("subscriptions", None, (3, 0x20)),
    (PROXY, None, (2, 0x20)),
];
/// For IMAP or news servers. What tells them apart is not known.
const PROXY: &str = "proxy";
/// What is opened: the letter, whether a name follows, and the item with the name.
type Launch = (&'static str, char, &'static str);
const IN_NOTES: [Launch; 7] = [
    (ABOUT_ITSELF, 'p', ""),
    ("frameset", 'F', "$DefaultFrameset"),
    ("XPage", '?', "$DefaultClientXPage"),
    // It names itself in an element of its own.
    ("composite application", 'k', ""),
    (FIRST_FILE, 'a', ""),
    (FIRST_LINK, 'd', ""),
    ("navigator", NAVIGATOR, "$DefaultNavigator"),
];
const IN_BROWSERS: [Launch; 8] = [
    (ABOUT_ITSELF, 'P', ""),
    ("frameset", 'S', "$DefaultWebFrameset"),
    ("page", 'E', "$DefaultWebLaunchPage"),
    ("navigator", 'L', "$DefaultWebNavigator"),
    ("XPage", '!', "$DefaultXPage"),
    ("first document in view", 'V', "$LaunchWebViewName"),
    (FIRST_LINK, 'D', ""),
    (LINK, 'T', ""),
];
const NAVIGATOR: char = 'l';
/// Together with the letter for navigators: a page takes its place, or it has the window
/// for itself.
const PAGE_AS_NAVIGATOR: char = 'W';
const PAGE_ITEM: &str = "$DefaultWebPage";
const SOLO: char = 's';
const ABOUT_POLICIES: [(&str, Option<char>); 3] = [
    (FIRST_TIME, None),
    ("when changed", Some('c')),
    ("never", Some('n')),
];
const PREVIEW_PLACES: [(&str, Option<char>); 4] = [
    ("bottom", None),
    ("bottom right", Some('w')),
    ("right", Some('x')),
    // The import of DXL stores this letter; the dialog of Notes shows the same for it.
    ("bottom", Some('y')),
];
/// What can be read with it, in the order of the numbers in the item.
const DATA_SERVICE_FOR: [&str; 3] = ["never", "views", "views and documents"];
/// The letters in `$Flags`, those in `$FlagsNoRefresh`, and the bits.
const UNREAD_TARGETS: [(&str, &str, u8); 3] = [
    ("never", "", 0),
    ("clustered servers", "Q", 0x40),
    ("all servers", "QU", 0xC0),
];
const UNREAD_BYTE: usize = 8;
const UNREAD_NEVER: char = 'v';

/// Counts the bytes of the replication flags behind those of the options.
const OF_REPLICATION: usize = 16;
/// The names of the texts that the note can have as items of their own.
const TEXT_ITEMS: [&str; 18] = [
    "$DefaultFrameset",
    "$DefaultClientXPage",
    "$DefaultNavigator",
    PAGE_ITEM,
    "$DefaultWebFrameset",
    "$DefaultWebLaunchPage",
    "$DefaultWebNavigator",
    "$DefaultXPage",
    "$LaunchWebViewName",
    "$LaunchXPageRunOnServer",
    "$AllowPost8HTML",
    "$DisallowOpenInNBP",
    "$DisableExport",
    "$CollationType",
    LANGUAGE_ITEM,
    SORT_ORDER_ITEM,
    THEME_ITEM,
    DAOS.0,
];
const LANGUAGE_ITEM: &str = "$DefaultLanguage";
/// Set if there is a default language.
const LANGUAGE_BIT: (usize, u8) = (8, 0x04);
const SORT_ORDER_ITEM: &str = "$DefaultCollation";
const THEME_ITEM: &str = "$DBTheme";
/// Items with a number.
const NUMBER_ITEMS: [&str; 4] = [
    "$RevisionsLimit",
    "$UpdatedByLimit",
    "$SoftDeleteExpireHours",
    DATA_SERVICE_ITEM,
];
const DATA_SERVICE_ITEM: &str = "$AllowRESTDbAPI";
/// The dialog of Notes takes no longer title.
const MOST_IN_TITLE: usize = 96;
/// Title, categories and the names of templates together, without the zero at the end.
const MOST_IN_HEADER: usize = 127;

/// Places in the header of the file.
const REPLICATION_FLAGS: usize = 0xBC;
const OPTIONS: usize = 0x2C4;
const NUMBERS: [usize; 3] = [0x320, 0x322, 0x328];
const HEADER_TITLE: usize = 0xC8;

/// The properties of a database.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DatabaseProperties {
    title: String,
    categories: String,
    template: String,
    inherits: String,
    flags: String,
    /// Those that a refresh of the design does not replace.
    own_flags: String,
    /// The options in the file header, then the flags for replication.
    bits: [u8; OF_REPLICATION + 2],
    texts: BTreeMap<&'static str, String>,
    /// As the items have them; 0 if there is none.
    numbers: [u16; 4],
}

impl DatabaseProperties {
    /// The name of the section with the properties.
    pub const HEADING: &'static str = "properties";
    /// The title of the element with the properties.
    pub const NAME: &'static str = "Properties";
    /// The names of the properties that need a look at the rest of the database.
    pub const SOFT_DELETIONS: &'static str = SOFT_DELETIONS;
    pub const NOTES: &'static str = NOTES;
    /// It stays as it is if the text does not have it.
    pub const MORE_FIELDS: &'static str = MORE_FIELDS;
    pub const BROWSERS: &'static str = BROWSERS;

    /// Reads them from the header of the file, and from the texts and numbers in the note
    /// with the icon.
    pub(crate) fn read(
        file: &[u8],
        text: impl Fn(&str) -> Option<String>,
        number: impl Fn(&str) -> Option<f64>,
    ) -> Self {
        let mut out = Self::of_header(file);
        if let Some(title) = text("$TITLE") {
            out.set_info(&title);
        }
        out.flags = text("$Flags").unwrap_or_default();
        out.own_flags = text("$FlagsNoRefresh").unwrap_or_default();
        for name in TEXT_ITEMS {
            if let Some(text) = text(name) {
                out.texts.insert(name, text);
            }
        }
        out.numbers = NUMBER_ITEMS.map(|name| number(name).unwrap_or_default() as u16);
        // The import of DXL stores a text, which the dialog of Notes shows like this.
        if text(DATA_SERVICE_ITEM).as_deref() == Some("1") {
            out.numbers[3] = 2;
        }
        out
    }

    /// Those of a database without a note for them. Its letters are the ones that fit the
    /// bits in the header.
    pub fn of_database_without_icon(file: &[u8]) -> Self {
        let mut out = Self::of_header(file);
        // As new databases of Notes have them: nothing comes from a template.
        out.own_flags = format!("r{UNREAD_NEVER}");
        for switch in &SWITCHES {
            if let (Some(letter), Some((at, bit))) = (switch.letter, switch.bit) {
                put_letter(&mut out.flags, letter, out.bits[at] & bit != 0);
            }
        }
        for (_, letter, (at, bit)) in TYPES {
            if let Some(letter) = letter.filter(|_| out.bits[at] & bit != 0) {
                put_letter(&mut out.flags, letter, true);
            }
        }
        for (number, at) in out.numbers.iter_mut().zip(NUMBERS) {
            let bytes = file.get(at..at + 2).and_then(|b| b.try_into().ok());
            *number = bytes.map_or(0, u16::from_le_bytes);
        }
        out
    }

    fn of_header(file: &[u8]) -> Self {
        let mut out = Self::default();
        if let Some(bytes) = file.get(OPTIONS..OPTIONS + OF_REPLICATION) {
            out.bits[..OF_REPLICATION].copy_from_slice(bytes);
        }
        if let Some(bytes) = file.get(REPLICATION_FLAGS..REPLICATION_FLAGS + 2) {
            out.bits[OF_REPLICATION..].copy_from_slice(bytes);
        }
        let title = file.get(HEADER_TITLE..=HEADER_TITLE + MOST_IN_HEADER);
        let title = title.and_then(|t| t.split(|b| *b == 0).next());
        out.set_info(&decode_lmbcs(title.unwrap_or_default()));
        out
    }

    /// Title, categories and names of templates are lines of one text.
    fn set_info(&mut self, info: &str) {
        let mut lines = info.split('\n');
        self.title = lines.next().unwrap_or_default().to_owned();
        for text in [&mut self.categories, &mut self.template, &mut self.inherits] {
            text.clear();
        }
        for line in lines {
            let (text, value) = match (line.strip_prefix("#1"), line.strip_prefix("#2")) {
                (Some(name), _) => (&mut self.template, name),
                (_, Some(name)) => (&mut self.inherits, name),
                _ => (&mut self.categories, line),
            };
            *text = value.to_owned();
        }
    }

    /// Title, categories and names of templates, as `$TITLE` and the header have them.
    pub fn info(&self) -> String {
        let mut out = self.title.clone();
        let lines = [
            ("", &self.categories),
            ("#1", &self.template),
            ("#2", &self.inherits),
        ];
        for (mark, text) in lines.into_iter().filter(|l| !l.1.is_empty()) {
            out += &format!("\n{mark}{text}");
        }
        out
    }

    /// The items with a text and what is in them now, `None` for those that the note does
    /// not need.
    pub fn text_items(&self) -> Vec<(&'static str, Option<String>)> {
        let mut out = vec![
            ("$TITLE", Some(self.info())),
            ("$Flags", Some(self.flags.clone())),
            ("$FlagsNoRefresh", Some(self.own_flags.clone())),
        ];
        let texts = TEXT_ITEMS.iter();
        out.extend(texts.map(|name| (*name, self.texts.get(name).cloned())));
        out
    }

    /// The items with a number. 0 stands for one that is not needed.
    pub fn number_items(&self) -> [(&'static str, u16); 4] {
        let mut numbers = NUMBER_ITEMS.iter().zip(self.numbers);
        std::array::from_fn(|_| numbers.next().map(|(n, v)| (*n, v)).unwrap_or_default())
    }

    /// Places in the header of the file with their new bytes, except for the title.
    pub fn header_bytes(&self) -> Vec<(usize, Vec<u8>)> {
        let mut out = vec![
            (OPTIONS, self.bits[..OF_REPLICATION].to_vec()),
            (REPLICATION_FLAGS, self.bits[OF_REPLICATION..].to_vec()),
        ];
        for (at, number) in NUMBERS.into_iter().zip(self.header_numbers()) {
            out.push((at, number.to_le_bytes().to_vec()));
        }
        out
    }

    /// The time for soft deletions is only there if they are switched on.
    fn header_numbers(&self) -> [u16; 3] {
        let [revisions, updated, hours, _] = self.numbers;
        let hours = match (self.is_on(SOFT_DELETIONS), hours) {
            (false, _) => 0,
            (true, 0) => 48,
            (true, hours) => hours,
        };
        [revisions, updated, hours]
    }

    /// The names of all properties with their values if nothing else is given.
    pub fn defaults() -> impl Iterator<Item = (&'static str, &'static str)> {
        PROPERTIES.iter().map(|p| (p.0, p.1))
    }

    /// One line for each property that is different from the usual, and for the most
    /// important ones.
    pub fn text(&self) -> String {
        let lines = PROPERTIES.iter().filter_map(|(name, usual, always)| {
            let value = self.get(name)?;
            let line = format!("{name}: {value}");
            (*always || value != *usual).then(|| line.trim_end().to_owned() + "\n")
        });
        lines.collect()
    }

    fn has(&self, letter: char) -> bool {
        self.flags.contains(letter)
    }

    fn is_on(&self, name: &str) -> bool {
        self.get(name).as_deref() == Some("yes")
    }

    fn text_of(&self, item: &str) -> &str {
        self.texts.get(item).map_or("", |t| t)
    }

    /// The value of a property, as the text shows it. `None` if there is none with this
    /// name.
    pub fn get(&self, name: &str) -> Option<String> {
        if let Some(switch) = SWITCHES.iter().find(|s| s.name == name) {
            // New mailboxes only have the bit for this one.
            let letter = switch.letter.filter(|_| name != COMPRESSION);
            let is_set = match (letter, switch.bit) {
                (Some(letter), _) => self.has(letter),
                (_, Some((at, bit))) => self.bits[at] & bit != 0,
                _ => false,
            };
            return Some(yes_or_no(is_set != switch.inverted));
        }
        if let Some((_, item, value, inverted)) = OWN_ITEMS.iter().find(|i| i.0 == name) {
            return Some(yes_or_no((self.text_of(item) == *value) != *inverted));
        }
        let own = |letter| self.own_flags.contains(letter);
        let named = |values: &[(&str, Option<char>)]| {
            let found = values.iter().find(|v| v.1.is_some_and(|c| self.has(c)));
            found.map_or(values[0].0, |v| v.0).to_owned()
        };
        Some(match name {
            TITLE => shown(&self.title),
            CATEGORIES => shown(&self.categories),
            TEMPLATE => shown(&self.template),
            INHERITS => shown(&self.inherits),
            TYPE => self.kind().to_owned(),
            "advanced template" => yes_or_no(own('t')),
            "single copy template" => yes_or_no(own('s')),
            // Can be inherited from the template, but that is switched off for this database.
            "track replies and forwards" => yes_or_no(own('f') || self.has('h') && !own('r')),
            NOTES => self.opened_in_notes(),
            BROWSERS => self.opened(&IN_BROWSERS).unwrap_or(AS_NOTES.into()),
            ABOUT => named(&ABOUT_POLICIES),
            PREVIEW => named(&PREVIEW_PLACES),
            THEME => shown(self.text_of(THEME_ITEM)),
            LANGUAGE => shown(self.text_of(LANGUAGE_ITEM)),
            SORT_ORDER => shown(self.text_of(SORT_ORDER_ITEM)),
            REPLICATE_UNREAD => {
                let letters = UNREAD_TARGETS.iter().rev();
                let mut fits = letters.filter(|t| t.1.chars().all(|c| self.has(c)));
                fits.next().map_or("never", |t| t.0).to_owned()
            }
            EXPIRE => match self.numbers[2] {
                0 => "48 hours".to_owned(),
                hours => format!("{hours} hours"),
            },
            "DAOS" => yes_or_no(self.text_of(DAOS.0) == "1"),
            DATA_SERVICE => {
                let what = DATA_SERVICE_FOR.get(usize::from(self.numbers[3]));
                (*what.unwrap_or(&DATA_SERVICE_FOR[0])).to_owned()
            }
            _ => {
                let at = LIMITS.iter().position(|l| *l == name)?;
                match self.numbers[at] {
                    0 => UNLIMITED.to_owned(),
                    count => count.to_string(),
                }
            }
        })
    }

    fn kind(&self) -> &'static str {
        let mut by_letter = TYPES.iter().filter(|t| t.1.is_some_and(|c| self.has(c)));
        let is_set = |(at, bit): (usize, u8)| self.bits[at] & bit != 0;
        let mut by_bit = TYPES.iter().filter(|t| t.1.is_none() && is_set(t.2));
        let found = by_letter.next().or_else(|| by_bit.next());
        found.map_or(STANDARD, |t| t.0)
    }

    fn opened(&self, places: &[Launch]) -> Option<String> {
        let (what, _, item) = places.iter().find(|l| self.has(l.1))?;
        Some(match *item {
            "" => (*what).to_owned(),
            item => format!("{what} {}", quoted(&shown(self.text_of(item)))),
        })
    }

    fn opened_in_notes(&self) -> String {
        let is_navigator = IN_NOTES.iter().find(|l| self.has(l.1)).map(|l| l.1) == Some(NAVIGATOR);
        if !is_navigator {
            return self.opened(&IN_NOTES).unwrap_or(LAST_VIEW.into());
        }
        let (what, name) = match self.has(PAGE_AS_NAVIGATOR) {
            true => ("page", self.text_of(PAGE_ITEM)),
            false => match self.text_of("$DefaultNavigator") {
                "" => ("navigator", FOLDERS),
                name => ("navigator", name),
            },
        };
        let window = if self.has(SOLO) { OWN_WINDOW } else { "" };
        format!("{what} {}{window}", quoted(&shown(name)))
    }

    /// Change a property to a value as the text has it.
    pub fn set(&mut self, name: &str, value: &str) -> Result<(), String> {
        match self.get(name) {
            None => return Err("there is no property with this name".into()),
            Some(old) if old == value => return Ok(()),
            _ => {}
        }
        if name == MORE_FIELDS {
            return Err("only Notes can change this".into());
        }
        if let Some(switch) = SWITCHES.iter().find(|s| s.name == name) {
            let on = is_yes(value)? != switch.inverted;
            if let Some(letter) = switch.letter {
                put_letter(&mut self.flags, letter, on);
            }
            if let Some((at, bit)) = switch.bit {
                self.put_bit(at, bit, on);
            }
            return Ok(());
        }
        if let Some((_, item, text, inverted)) = OWN_ITEMS.iter().find(|i| i.0 == name) {
            let on = is_yes(value)? != *inverted;
            self.put_text(item, if on { text } else { "" });
            return Ok(());
        }
        match name {
            TITLE => {
                self.title = line(value, MOST_IN_TITLE)?;
            }
            CATEGORIES => {
                if value.starts_with('#') {
                    return Err("this cannot begin with '#'".into());
                }
                self.categories = line(value, MOST_IN_HEADER)?;
            }
            TEMPLATE => self.template = line(value, MOST_IN_HEADER)?,
            INHERITS => self.inherits = line(value, MOST_IN_HEADER)?,
            TYPE => self.set_kind(value)?,
            "advanced template" => put_letter(&mut self.own_flags, 't', is_yes(value)?),
            "single copy template" => put_letter(&mut self.own_flags, 's', is_yes(value)?),
            "track replies and forwards" => {
                let on = is_yes(value)?;
                put_letter(&mut self.own_flags, 'f', on);
                put_letter(&mut self.own_flags, 'r', !on);
            }
            NOTES => self.open_in_notes(value)?,
            BROWSERS => self.open_in_browsers(value)?,
            ABOUT => put_choice(&mut self.flags, &ABOUT_POLICIES, value)?,
            PREVIEW => put_choice(&mut self.flags, &PREVIEW_PLACES, value)?,
            THEME => self.put_text(THEME_ITEM, &line(value, MOST_IN_HEADER)?),
            LANGUAGE => {
                self.put_text(LANGUAGE_ITEM, &language(value)?);
                self.put_bit(LANGUAGE_BIT.0, LANGUAGE_BIT.1, !value.is_empty());
            }
            SORT_ORDER => self.put_text(SORT_ORDER_ITEM, &language(value)?),
            REPLICATE_UNREAD => {
                let found = UNREAD_TARGETS.iter().find(|t| t.0 == value);
                let names = UNREAD_TARGETS.iter().map(|t| t.0);
                let (_, letters, bits) = found.ok_or_else(|| one_of(names))?;
                for flags in [&mut self.flags, &mut self.own_flags] {
                    for letter in ['Q', 'U'] {
                        put_letter(flags, letter, letters.contains(letter));
                    }
                }
                put_letter(&mut self.own_flags, UNREAD_NEVER, letters.is_empty());
                self.put_bit(UNREAD_BYTE, 0xC0, false);
                self.put_bit(UNREAD_BYTE, *bits, true);
            }
            EXPIRE => {
                let hours = value.strip_suffix(" hours").and_then(|h| h.parse().ok());
                let hours = hours.filter(|h| (1..=9999).contains(h));
                self.numbers[2] = hours.ok_or("this is a time such as 48 hours")?;
            }
            DATA_SERVICE => {
                let found = (0..).zip(DATA_SERVICE_FOR).find(|d| d.1 == value);
                self.numbers[3] = found.ok_or_else(|| one_of(DATA_SERVICE_FOR.into_iter()))?.0;
            }
            "DAOS" => {
                let on = is_yes(value)?;
                self.put_text(DAOS.0, if on { "1" } else { "0" });
                self.put_bit(DAOS.1, DAOS.2, on);
            }
            _ => {
                let at = LIMITS.iter().position(|l| *l == name);
                let count = match value {
                    UNLIMITED => Some(0),
                    value => value.parse().ok().filter(|n| (1..=999).contains(n)),
                };
                let count = count.ok_or("this is unlimited or a number from 1 to 999")?;
                self.numbers[at.unwrap_or_default()] = count;
            }
        }
        Ok(())
    }

    /// Whether everything fits in the header of the file.
    pub fn check(&self) -> Result<(), String> {
        match encode_lmbcs(&self.info()).len() {
            0..=MOST_IN_HEADER => Ok(()),
            _ => Err(format!(
                "title, categories and names of templates are longer than {MOST_IN_HEADER} bytes \
                 together"
            )),
        }
    }

    fn put_bit(&mut self, at: usize, bit: u8, on: bool) {
        match on {
            true => self.bits[at] |= bit,
            false => self.bits[at] &= !bit,
        }
    }

    fn put_text(&mut self, item: &'static str, text: &str) {
        match text {
            "" => self.texts.remove(item),
            text => self.texts.insert(item, text.to_owned()),
        };
    }

    fn set_kind(&mut self, value: &str) -> Result<(), String> {
        if self.kind() == PROXY {
            return Err("only Notes can change this kind of database".into());
        }
        let found = TYPES.iter().find(|t| t.0 == value && value != PROXY);
        if found.is_none() && value != STANDARD {
            let names = TYPES.iter().map(|t| t.0).filter(|n| *n != PROXY);
            return Err(one_of([STANDARD].into_iter().chain(names)));
        }
        for (name, letter, (at, bit)) in TYPES {
            if let Some(letter) = letter {
                put_letter(&mut self.flags, letter, name == value);
            }
            self.put_bit(at, bit, name == value);
        }
        Ok(())
    }

    fn clear(&mut self, places: &[Launch]) {
        for (_, letter, _) in places {
            put_letter(&mut self.flags, *letter, false);
        }
    }

    /// The name stays when something else is opened, as in Notes.
    fn open(&mut self, places: &[Launch], value: &str) -> Result<(), String> {
        for (what, letter, item) in places {
            let rest = value.strip_prefix(what);
            let name = match (*item, rest) {
                ("", Some("")) => None,
                (item, Some(rest)) if !item.is_empty() && rest.starts_with(' ') => {
                    match take_quoted(rest.trim_start()) {
                        Some((name, "")) => Some(line(&name, 255)?),
                        _ => continue,
                    }
                }
                _ => continue,
            };
            if name.as_deref() == Some("") {
                return Err(format!("the name of the {what} is missing"));
            }
            if *letter == 'T' {
                return Err("another document can only be chosen in Designer".into());
            }
            self.clear(places);
            put_letter(&mut self.flags, *letter, true);
            // Notes has no name for its own navigator.
            let is_usual = *letter == NAVIGATOR && name.as_deref() == Some(FOLDERS);
            if let Some(name) = name {
                self.put_text(item, if is_usual { "" } else { &name });
            }
            return Ok(());
        }
        let shown = places.iter().filter(|l| l.1 != 'T').map(|l| match l.2 {
            "" => l.0.to_owned(),
            _ => format!("{} \"…\"", l.0),
        });
        let mut names: Vec<String> = shown.collect();
        names.dedup();
        Err(one_of(names.iter().map(|n| &n[..])))
    }

    fn open_in_notes(&mut self, value: &str) -> Result<(), String> {
        let mut new = self.clone();
        new.clear(&IN_NOTES);
        for letter in [PAGE_AS_NAVIGATOR, SOLO] {
            put_letter(&mut new.flags, letter, false);
        }
        let (place, is_solo) = match value.strip_suffix(OWN_WINDOW) {
            Some(place) => (place, true),
            None => (value, false),
        };
        let page = place.strip_prefix("page ").and_then(take_quoted);
        match page {
            Some((name, "")) if !name.is_empty() => {
                put_letter(&mut new.flags, NAVIGATOR, true);
                put_letter(&mut new.flags, PAGE_AS_NAVIGATOR, true);
                new.put_text(PAGE_ITEM, &line(&name, 255)?);
            }
            _ if value == LAST_VIEW => {}
            _ => new.open(&IN_NOTES, place).map_err(|e| {
                e.replacen("one of: ", &format!("one of: {LAST_VIEW}, page \"…\", "), 1)
            })?,
        }
        if is_solo && !new.has(NAVIGATOR) {
            return Err("only navigators and pages can have a window of their own".into());
        }
        put_letter(&mut new.flags, SOLO, is_solo);
        *self = new;
        Ok(())
    }

    fn open_in_browsers(&mut self, value: &str) -> Result<(), String> {
        if value == AS_NOTES {
            self.clear(&IN_BROWSERS);
            return Ok(());
        }
        let opened = self.open(&IN_BROWSERS, value);
        opened.map_err(|e| e.replacen("one of: ", &format!("one of: {AS_NOTES}, "), 1))
    }

    /// The kind and name of the element that is opened in Notes or in browsers.
    pub fn opened_element(&self, name: &str) -> Option<(String, String)> {
        let value = self.get(name)?;
        let value = value.strip_suffix(OWN_WINDOW).unwrap_or(&value);
        let at = value.find('"')?;
        let (name, _) = take_quoted(&value[at..])?;
        Some((value[..at].trim_end().to_owned(), name))
    }
}

fn shown(text: &str) -> String {
    let shown = |c: char| if c.is_control() { '\u{FFFD}' } else { c };
    text.chars().map(shown).collect()
}

fn put_letter(flags: &mut String, letter: char, on: bool) {
    match (flags.contains(letter), on) {
        (false, true) => flags.push(letter),
        (true, false) => flags.retain(|c| c != letter),
        _ => {}
    }
}

fn put_choice(
    flags: &mut String,
    values: &[(&str, Option<char>)],
    value: &str,
) -> Result<(), String> {
    let found = values.iter().find(|v| v.0 == value);
    let is_first = |i: usize| !values[..i].iter().any(|v| v.0 == values[i].0);
    let names = (0..values.len()).filter(|i| is_first(*i));
    let found = found.ok_or_else(|| one_of(names.map(|i| values[i].0)))?;
    for letter in values.iter().filter_map(|v| v.1) {
        put_letter(flags, letter, found.1 == Some(letter));
    }
    Ok(())
}

fn line(value: &str, most: usize) -> Result<String, String> {
    if value.contains(|c: char| c.is_control() || c == '\u{FFFD}') {
        return Err("this has a character that is not possible here".into());
    }
    let stored = encode_lmbcs(value);
    if stored.len() > most {
        return Err(format!("this is longer than {most} bytes"));
    }
    match decode_lmbcs(&stored) == value {
        true => Ok(value.to_owned()),
        false => Err("this has characters that Notes cannot store".into()),
    }
}

/// Such as `de` or `de-AT`.
fn language(value: &str) -> Result<String, String> {
    let is_code = |c: char| c.is_ascii_alphanumeric() || c == '-';
    match value.len() <= 20 && value.chars().all(is_code) {
        true => Ok(value.to_owned()),
        false => Err("this is the code of a language, such as de or de-AT".into()),
    }
}
