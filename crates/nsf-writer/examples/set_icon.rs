//! Writes the icon into a copy of a database that has none.
//!
//! `set_icon <source.nsf> <new.nsf> <icon.bmp>`
//! The picture is an uncompressed BMP file with 32 x 32 pixels and 24 bits per
//! pixel; magenta (255, 0, 255) becomes transparent. The source is only read
//! and an existing output file is never overwritten.

use std::io::Write as _;

use nsf_core::Database;
use nsf_writer::{edit::now, set_icon, Icon};

const SIZE: usize = 32;
const MAGENTA: [u8; 3] = [255, 0, 255];

fn read_bmp(data: &[u8]) -> Option<Icon> {
    let word = |at: usize| Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?));
    let long = |at: usize| Some(i32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let height = long(22)?;
    let known = data.starts_with(b"BM")
        && long(18)? == SIZE as i32
        && height.unsigned_abs() as usize == SIZE
        && word(28)? == 24
        && long(30)? == 0;
    let start = usize::try_from(long(10)?).ok()?;
    let rows = data.get(start..)?.get(..SIZE * SIZE * 3)?;
    let mut icon = Icon {
        pixels: [[None; SIZE]; SIZE],
    };
    for (i, row) in rows.chunks(SIZE * 3).enumerate() {
        // A positive height means that the rows go from bottom to top.
        let y = if height > 0 { SIZE - 1 - i } else { i };
        for (pixel, bgr) in icon.pixels[y].iter_mut().zip(row.chunks(3)) {
            *pixel = Some([bgr[2], bgr[1], bgr[0]]).filter(|&color| color != MAGENTA);
        }
    }
    known.then_some(icon)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [source, output, picture] = &args[..] else {
        return Err("usage: set_icon <source> <new file> <icon.bmp>".into());
    };
    let icon = read_bmp(&std::fs::read(picture)?)
        .ok_or("the picture is no uncompressed BMP file with 32 x 32 pixels and 24 bits")?;
    let db = Database::open(&std::fs::read(source)?)?;
    let image = set_icon(&db, &icon, now()?)?;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?
        .write_all(&image)?;
    println!("written to {output}");
    Ok(())
}
