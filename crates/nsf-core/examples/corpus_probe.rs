//! Developer-only aggregate probe. Prints no field values or note contents.
//!
//! `cargo run -p nsf-core --example corpus_probe -- corpus/fixtures`

use std::collections::BTreeMap;
use std::path::PathBuf;

use nsf_core::{ContainerStatus, Database, FieldKind, ItemWalkStop};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("corpus/fixtures"));
    let mut paths: Vec<_> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file())
        .collect();
    paths.sort();
    println!("file\tstatus\tnotes\tdocs\titems_ok\titems_stop\tunexplained\tns_notes\tns_accounted\thtml_fields\trt_fields\tcd_notes\tcd_records\tattach_notes\tattach_imgs\tattach_files\tattach_bytes");
    for path in paths {
        let bytes = std::fs::read(&path)?;
        let db = Database::open(&bytes)?;
        let inspect = db.inspect();
        let en = db.enumerate_notes().unwrap_or_default();
        let bdb = db.bucket_descriptor_block().ok().flatten();
        let mut items_ok = 0usize;
        let mut items_stop = 0usize;
        let mut unexplained = 0usize;
        let mut ns_notes = 0usize;
        let mut ns_accounted = 0usize;
        let mut html_fields = 0usize;
        let mut rt_fields = 0usize;
        let mut cd_notes = 0usize;
        let mut cd_records = 0usize;
        let mut attach_notes = 0usize;
        let mut attach_imgs = 0usize;
        let mut attach_files = 0usize;
        let mut attach_bytes = 0usize;
        let mut docs = 0usize;
        for note in &en.notes {
            if note.header.note_class.is_document() {
                docs += 1;
            }
            let w = db.note_fields_walk(note);
            if matches!(w.stop, ItemWalkStop::Complete) {
                items_ok += 1;
            } else {
                items_stop += 1;
            }
            unexplained += w
                .unreached
                .iter()
                .filter(|u| u.reason == nsf_core::UnreachedReason::Unexplained)
                .count();
            let has_ns = w.external_bytes_available > 0 || w.external_bytes_used > 0;
            if has_ns {
                ns_notes += 1;
                if w.external_bytes_used == w.external_bytes_available {
                    ns_accounted += 1;
                }
            }
            let kinds: BTreeMap<u16, FieldKind> = w
                .items
                .iter()
                .map(|it| {
                    (
                        it.name_id,
                        bdb.as_ref()
                            .map(|b| b.field_kind(it.name_id))
                            .unwrap_or(FieldKind::Unknown),
                    )
                })
                .collect();
            for it in &w.items {
                match kinds
                    .get(&it.name_id)
                    .copied()
                    .unwrap_or(FieldKind::Unknown)
                {
                    FieldKind::Html => html_fields += 1,
                    FieldKind::RichText => rt_fields += 1,
                    _ => {}
                }
            }
            let content = db.rich_text(note);
            let records: usize = content.iter().map(|c| c.record_count).sum();
            if records > 0 {
                cd_notes += 1;
                cd_records += records;
                let before = attach_imgs + attach_files;
                for a in content.iter().flat_map(|c| &c.attachments) {
                    match a.kind {
                        nsf_core::AttachmentKind::Image => attach_imgs += 1,
                        nsf_core::AttachmentKind::File => attach_files += 1,
                    }
                    attach_bytes += a.data.len();
                }
                attach_notes += usize::from(attach_imgs + attach_files > before);
            }
        }
        let status = match inspect.status {
            ContainerStatus::Readable => "readable",
            ContainerStatus::Empty => "empty",
            ContainerStatus::OpaqueOrEncrypted => "opaque",
            ContainerStatus::UnsupportedOrCorrupt => "unsupported",
        };
        println!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            path.file_name().and_then(|s| s.to_str()).unwrap_or("?"),
            status,
            en.notes.len(),
            docs,
            items_ok,
            items_stop,
            unexplained,
            ns_notes,
            ns_accounted,
            html_fields,
            rt_fields,
            cd_notes,
            cd_records,
            attach_notes,
            attach_imgs,
            attach_files,
            attach_bytes
        );
    }
    Ok(())
}
