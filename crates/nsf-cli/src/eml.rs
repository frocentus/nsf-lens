//! `nsf-lens mails`: documents as `.eml` files.

use std::path::Path;

use std::collections::BTreeSet;

use nsf_core::{AddressBook, Database, ResolvedNote, Settings};

use crate::attachments;

/// What was written.
#[derive(Debug, Default)]
pub struct Summary {
    pub mails: usize,
    /// Documents that are no mails.
    pub others: usize,
    /// Mails in which something is missing.
    pub incomplete: usize,
    /// Names for which no internet address is known.
    pub unknown: BTreeSet<String>,
}

/// Write the mails, or only the note `only`, to a new or empty directory.
pub fn write_mails(
    db: &Database,
    only: Option<u32>,
    settings: &Settings,
    addresses: &AddressBook,
    dir: &Path,
) -> Result<Summary, String> {
    let notes = db.enumerate_notes().map_err(|e| e.to_string())?.notes;
    let chosen = |n: &&ResolvedNote| match only {
        Some(id) => n.rrv_identifier == id,
        None => {
            n.header.note_class.is_document() && !n.header.is_likely_deletion_stub() && !n.in_trash
        }
    };
    let notes: Vec<&ResolvedNote> = notes.iter().filter(chosen).collect();
    if let (Some(id), true) = (only, notes.is_empty()) {
        return Err(format!("no note 0x{id:X}"));
    }
    attachments::prepare_target(dir)?;
    let mut summary = Summary::default();
    for note in notes {
        if only.is_none() && !db.is_mail(note) {
            summary.others += 1;
            continue;
        }
        let mail = db.mail(note, Some(settings), addresses);
        let path = dir.join(format!("{:X}.eml", note.rrv_identifier));
        std::fs::write(&path, &mail.data)
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        summary.mails += 1;
        summary.incomplete += usize::from(!mail.problems.is_empty());
        summary.unknown.extend(mail.names_without_address);
        for problem in &mail.problems {
            let problem = attachments::printable(problem);
            eprintln!("0x{:X}: {problem}", note.rrv_identifier);
        }
    }
    Ok(summary)
}
