//! Truncation and header-mutation smoke test over local fixtures.
//! `cargo run -p nsf-core --example robustness_smoke -- corpus/fixtures`
//!
//! The arguments are directories or single files.
//!
//! This is not a coverage-guided fuzzer; it catches panics/hangs on a small
//! deterministic set of malformed inputs through the same public pipeline as
//! `nsf-lens inspect`.

use std::panic::{catch_unwind, AssertUnwindSafe};

fn exercise(db: &nsf_core::Database) {
    let _ = db.inspect();
    let mut views = 3;
    let settings = nsf_core::Settings {
        locale: nsf_core::Locale::german(),
        now: nsf_core::Timedate::EMPTY,
        user_name: String::new(),
    };
    let _ = db.access_control_list();
    for note in db.enumerate_notes().map(|e| e.notes).unwrap_or_default() {
        for file in db.file_objects(&note) {
            let _ = db.read_file_object(&file);
        }
        let _ = db.rich_text(&note);
        let _ = db.rich_text_html(&note, Some(&settings), &|_| None);
        let _ = db.mail(&note, Some(&settings));
        if let Ok(Some(design)) = db.view_design(&note) {
            for formula in design.columns.iter().filter_map(|c| c.formula()).flatten() {
                let _ = formula.source(&settings.locale);
            }
        }
        if let Ok(Some(index)) = db.view_index(&note) {
            for sorting in 0..index.sortings {
                if let Ok(mut rows) = index.rows(sorting) {
                    nsf_core::replace_row_codes(&mut rows);
                }
            }
        }
        // Each one reads all documents, so a few must do.
        let is_view = note.header.note_class.0 & nsf_core::NoteClass::VIEW != 0;
        if is_view && views > 0 && db.calculate_view(&note, 0, &settings).is_ok() {
            views -= 1;
        }
        for entity in db.mime_content(&note).entities {
            if let Ok(data) = db.read_mime_entity(&entity) {
                let _ = entity.text(&data);
            }
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut wanted: Vec<_> = std::env::args().skip(1).collect();
    if wanted.is_empty() {
        wanted.push("corpus/fixtures".into());
    }
    let mut paths = Vec::new();
    for path in wanted.into_iter().map(std::path::PathBuf::from) {
        if path.is_dir() {
            let entries = std::fs::read_dir(path)?;
            paths.extend(entries.filter_map(|e| e.ok().map(|e| e.path())));
        } else {
            paths.push(path);
        }
    }
    paths.retain(|p| p.is_file());
    paths.sort();

    let mut cases = 0usize;
    let mut panics = 0usize;
    let mut opened = 0usize;
    for path in &paths {
        let original = std::fs::read(path)?;
        let len = original.len();
        let mut cuts = vec![
            0,
            1,
            5,
            6,
            7,
            9,
            63,
            64,
            69,
            127,
            133,
            134,
            519,
            520,
            643,
            644,
            1023,
            1024,
            len / 2,
            len.saturating_sub(1),
            len,
        ];
        cuts.sort_unstable();
        cuts.dedup();
        for cut in cuts.into_iter().filter(|&n| n <= len) {
            let bytes = &original[..cut];
            cases += 1;
            let result = catch_unwind(AssertUnwindSafe(|| {
                if let Ok(db) = nsf_core::Database::open(bytes) {
                    exercise(&db);
                    true
                } else {
                    false
                }
            }));
            match result {
                Ok(did_open) => opened += usize::from(did_open),
                Err(_) => {
                    panics += 1;
                    eprintln!("PANIC (truncated to {cut}) in {}", path.display());
                }
            }
        }

        // Mutate one byte at a time in the fixed header area and around the
        // Information2 block; a mutated file is allowed to error, never panic.
        let mutation_points: Vec<usize> = (0..len.min(1024)).step_by(61).collect();
        for offset in mutation_points {
            let mut mutated = original.clone();
            mutated[offset] ^= 0xA5;
            cases += 1;
            let result = catch_unwind(AssertUnwindSafe(|| {
                if let Ok(db) = nsf_core::Database::open(&mutated) {
                    exercise(&db);
                }
            }));
            if result.is_err() {
                panics += 1;
                eprintln!("PANIC (byte {offset} xor A5) in {}", path.display());
            }
        }
    }
    println!(
        "robustness_smoke: files={} cases={} opened_after_truncation={} panics={}",
        paths.len(),
        cases,
        opened,
        panics
    );
    if panics == 0 {
        Ok(())
    } else {
        Err(format!("{panics} panics").into())
    }
}
