//! Creates the stored index of views or brings it up to date, in a copy of a
//! database.
//!
//! `update_view <source.nsf> <new.nsf> <view-note-id-hex>...`
//! The views are calculated with the regional settings of the United States. The
//! source is only read and an existing output file is never overwritten.

use std::io::Write as _;

use nsf_core::{Locale, Settings};
use nsf_writer::{edit::now, update_view_index};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [source, output, views @ ..] = &args[..] else {
        return Err("usage: update_view <source> <new file> <view note id>...".into());
    };
    if views.is_empty() {
        return Err("no view given".into());
    }
    let settings = Settings {
        locale: Locale::us(),
        now: now()?,
        user_name: String::new(),
    };
    let mut image = std::fs::read(source)?;
    for view in views {
        let view = u32::from_str_radix(view.trim_start_matches("0x"), 16)?;
        let db = nsf_core::Database::open(&image)?;
        image = update_view_index(&db, view, &settings, settings.now)?;
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?
        .write_all(&image)?;
    println!("{} views updated, written to {output}", views.len());
    Ok(())
}
