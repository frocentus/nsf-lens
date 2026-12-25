//! Profile documents: settings that formulas and scripts read by a name.

use crate::lmbcs::{decode_lmbcs, encode_lmbcs};
use crate::{Database, FieldKind, NoteClass, ResolvedNote, Result};

const PREFIX: &[u8] = b"$profile_";

/// A profile document. Notes stores its name and user in lower case.
#[derive(Debug, Clone)]
pub struct ProfileDocument {
    pub note: ResolvedNote,
    pub name: String,
    /// Mostly the name of a user; empty if there is one document for all.
    pub user: String,
}

impl Database {
    /// The profile documents, by name and user.
    pub fn profile_documents(&self) -> Result<Vec<ProfileDocument>> {
        let names = self.bucket_descriptor_block()?;
        let mut found = Vec::new();
        for note in self.enumerate_notes()?.notes {
            if !note.is_profile() || note.in_trash {
                continue;
            }
            let items = self.note_items(&note);
            let mut items = items.iter();
            let item = items.find(|i| {
                names.as_ref().and_then(|n| n.name(i.name_id)) == Some("$Name")
                    && i.effective_kind(FieldKind::Text) == FieldKind::Text
            });
            if let Some((name, user)) = item.and_then(|i| parse(i.data())) {
                found.push(ProfileDocument { note, name, user });
            }
        }
        found.sort_by(|a, b| (&a.name, &a.user).cmp(&(&b.name, &b.user)));
        Ok(found)
    }
}

impl ResolvedNote {
    /// Is this a profile document? They are in no view, and no search finds them.
    pub fn is_profile(&self) -> bool {
        self.header.note_class == NoteClass(1)
            && self.header.status_flags & crate::note::HIDDEN != 0
            && !self.header.is_likely_deletion_stub()
    }
}

/// The value of the field `$Name` in the profile document with this name.
pub fn profile_key(name: &str, user: &str) -> String {
    let name = name.to_lowercase();
    let len = encode_lmbcs(&name).len();
    format!("$profile_{len:03}{name}_{}", user.to_lowercase())
}

fn parse(value: &[u8]) -> Option<(String, String)> {
    let rest = value.strip_prefix(PREFIX)?;
    let len: usize = std::str::from_utf8(rest.get(..3)?).ok()?.parse().ok()?;
    let name = rest.get(3..3 + len)?;
    let user = rest.get(3 + len..)?.strip_prefix(b"_")?;
    Some((decode_lmbcs(name), decode_lmbcs(user)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_as_in_notes() {
        // From a profile document that Notes created.
        let stored =
            b"$profile_014\x81bersicht \x84\x94 \x82_gr\x94\xe1e \x84 \x03\x80uro \x06\x88";
        let key = profile_key(
            "\u{dc}bersicht \u{c4}\u{d6} \u{e9}",
            "Gr\u{f6}\u{df}e \u{c4} \u{20ac}uro \u{141}",
        );
        assert_eq!(encode_lmbcs(&key), stored);
        let (name, user) = parse(stored).unwrap();
        assert_eq!(profile_key(&name, &user), key);
        assert_eq!(parse(b"$profile_009(klammer)_a_b").unwrap().1, "a_b");
        for wrong in [
            &b"$profile_"[..],
            b"$profile_xyza_",
            b"$profile_010a_",
            b"Name",
        ] {
            assert!(parse(wrong).is_none());
        }
    }
}
