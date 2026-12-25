//! Internet addresses of the names in an address book, such as `names.nsf`.

use std::collections::hash_map::Entry;
use std::collections::HashMap;

use crate::database::{Database, ResolvedNote};
use crate::formula::abbreviate;
use crate::Result;

/// The internet addresses of people and groups, by their names in Notes.
#[derive(Debug, Clone, Default)]
pub struct AddressBook {
    /// `None` for a name with several addresses.
    addresses: HashMap<String, Option<String>>,
}

impl AddressBook {
    /// Add the people and groups of an address book. The books that were added
    /// before have precedence for a name.
    pub fn add(&mut self, db: &Database) -> Result<()> {
        let mut found: HashMap<String, Option<String>> = HashMap::new();
        for note in db.enumerate_notes()?.notes {
            let header = &note.header;
            let is_document = header.note_class.is_document() && !header.is_likely_deletion_stub();
            if note.in_trash || !is_document {
                continue;
            }
            let Some((names, address)) = entry(db, &note) else {
                continue;
            };
            for name in names {
                let name = key(&name);
                if name.is_empty() {
                    continue;
                }
                match found.entry(name) {
                    Entry::Vacant(place) => drop(place.insert(Some(address.clone()))),
                    Entry::Occupied(mut other) => {
                        let is_same = |a: &String| a.eq_ignore_ascii_case(&address);
                        if !other.get().as_ref().is_some_and(is_same) {
                            other.insert(None);
                        }
                    }
                }
            }
        }
        for (name, address) in found {
            self.addresses.entry(name).or_insert(address);
        }
        Ok(())
    }

    /// The address for a name such as `CN=Eva Muster/O=Acme`, `Eva Muster/Acme`
    /// or `Eva Muster/Acme@ACME`. There is none if several entries with
    /// different addresses have this name.
    pub fn address_of(&self, name: &str) -> Option<&str> {
        // What follows is the domain of Notes.
        let name = name.split_once('@').map_or(name, |n| n.0);
        self.addresses.get(&key(name))?.as_deref()
    }
}

fn key(name: &str) -> String {
    abbreviate(name.trim()).to_lowercase()
}

/// The names and the address of a person or a group.
fn entry(db: &Database, note: &ResolvedNote) -> Option<(Vec<String>, String)> {
    let text = |wanted: &str| db.texts_of(note, wanted);
    let first = |wanted: &str| text(wanted).into_iter().next().unwrap_or_default();
    let mut names = match first("Type").as_str() {
        "Person" => text("FullName"),
        "Group" => text("ListName"),
        _ => return None,
    };
    if names.iter().all(|n| n.trim().is_empty()) {
        let name = format!("{} {}", first("FirstName"), first("LastName"));
        names = vec![name.trim().to_owned()];
    }
    // In personal address books, this can be where the address is entered. It
    // can also be the name in Notes with its domain.
    let mail = first("MailAddress");
    if internet_address(&mail).is_none() {
        names.extend(mail.split('@').next().map(str::to_owned));
    }
    let addresses = [first("InternetAddress"), mail];
    let address = addresses.iter().find_map(|a| internet_address(a))?;
    Some((names, address))
}

fn internet_address(text: &str) -> Option<String> {
    let text = match text.trim().strip_suffix('>') {
        Some(text) => text.rsplit_once('<')?.1,
        None => text.trim(),
    };
    let (name, domain) = text.rsplit_once('@')?;
    let is_wrong = |c: char| c.is_control() || c.is_whitespace() || "<>,;\"/=".contains(c);
    let is_valid = !name.is_empty() && !domain.is_empty() && !text.contains(is_wrong);
    is_valid.then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_of_the_internet() {
        let address = |text| internet_address(text).unwrap_or_default();
        assert_eq!(address(" eva@example "), "eva@example");
        assert_eq!(address("Eva <eva@example>"), "eva@example");
        for text in [
            "",
            "Eva Muster/Acme@ACME",
            "CN=Eva@ACME",
            "@x",
            "a@",
            "a@b, c@d",
        ] {
            assert_eq!(internet_address(text), None, "{text}");
        }
    }
}
