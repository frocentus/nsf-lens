//! The header area of a form, which stays at its place when people scroll: its height,
//! scroll bars and border. Notes stores them as a frameset with two frames.

use crate::form_items::NONE;
use crate::frames::{FRAME, FRAMESET};
use crate::reader::u16_at;
use crate::text_styles::{color_text, parse_color};
use crate::{walk_cd, ViewOptions};

/// What Designer chooses for a new one.
pub(crate) const USUAL: &str = "100px high, no scroll bars, 3D border";
const LIKE_CONTENTS: &str = "as high as its contents";

/// The frameset of a new one, with the frames for the header and for all others.
const NEW: &str = "efff18000200030000000000000000000000000000000000\
    f0ff3a005500000001000000000000000000000000000100ffffff000500000000000200000000000000010000000000\
    0000010064000300010\
    0f1ff34001900000000400100020000000000000000000000000000000100000000000000010000000000000000000100\
    00000000f6ff270000000000010000000d00000000000000000000000000486561646572526567696f6e0000\
    f1ff34001800000000400000030000000000000000000000000000000100000000000000010000000000000000000100\
    00000000f6ff250000000000010000000b00000000000000000000000000426f6479526567696f6e0000";

// Places in the record of the frameset without signature and length.
const SET_SIZE: usize = 54;
const SET_3D: usize = 4;
const SET_WIDTHS: [usize; 2] = [10, 12];
const ROWS: usize = 30;
const FIRST_ROW: usize = 46;
const PIXELS: u16 = 1;
const PERCENT: u16 = 2;
/// Designer offers no more, as there has to be a place for the rest.
const MOST_PERCENT: u16 = 90;

// Places in the record of a frame.
const FRAME_SIZE: usize = 32;
const HAS_3D: usize = 6;
const IS_FIXED: usize = 7;
const SCROLL_BARS: usize = 8;
const COLOR: usize = 24;
const EXACT: u16 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Look {
    /// Whether the value is in percent, and the value. `None` if it is as high as its contents.
    height: Option<(bool, u16)>,
    /// `Some(true)` always, `Some(false)` never, `None` if necessary.
    scroll_bars: Option<bool>,
    is_fixed: bool,
    border: u16,
    is_3d: bool,
    /// `None` if it is no exact color.
    color: Option<[u8; 3]>,
}

/// Where the records of the frameset and of its two frames have their contents in the item.
fn places(item: &[u8]) -> Option<[usize; 3]> {
    let walk = walk_cd(item);
    let place = |body: &[u8]| body.as_ptr() as usize - item.as_ptr() as usize;
    let found = |signature: u16, size: usize| {
        let records = walk
            .records
            .iter()
            .filter(move |r| r.signature == signature);
        let records = records.filter(move |r| r.body.len() >= size);
        records.map(|r| place(r.body)).collect::<Vec<_>>()
    };
    let (sets, frames) = (found(FRAMESET, SET_SIZE), found(FRAME, FRAME_SIZE));
    let ([set], [header, rest]) = (&sets[..], &frames[..]) else {
        return None;
    };
    let is_known = walk.unread == 0 && u16_at(item, set + ROWS) == 2;
    is_known.then_some([*set, *header, *rest])
}

impl Look {
    fn read(item: &[u8], is_like_contents: bool) -> Option<Self> {
        let [set, header, _] = places(item)?;
        let (unit, height) = (
            u16_at(item, set + FIRST_ROW),
            u16_at(item, set + FIRST_ROW + 2),
        );
        let height = match (is_like_contents, unit) {
            (true, _) => None,
            (_, PIXELS) => Some((false, height)),
            (_, PERCENT) => Some((true, height)),
            _ => return None,
        };
        let color = header + COLOR;
        let is_exact = u16_at(item, color) == EXACT;
        Some(Self {
            height,
            scroll_bars: match u16_at(item, header + SCROLL_BARS) {
                1 => Some(true),
                2 => Some(false),
                _ => None,
            },
            is_fixed: item[header + IS_FIXED] != 0,
            border: u16_at(item, set + SET_WIDTHS[0]),
            is_3d: item[header + HAS_3D] != 0,
            color: is_exact.then(|| [item[color + 2], item[color + 3], item[color + 4]]),
        })
    }

    fn text(&self) -> String {
        let mut parts = vec![match self.height {
            Some((false, pixels)) => format!("{pixels}px high"),
            Some((true, percent)) => format!("{percent}% high"),
            None => LIKE_CONTENTS.to_owned(),
        }];
        let mut add = |is_set: bool, text: &str| parts.extend(is_set.then(|| text.to_owned()));
        add(self.scroll_bars == Some(true), "scroll bars");
        add(self.scroll_bars == Some(false), "no scroll bars");
        add(self.is_fixed, "fixed size");
        add(self.border > 0, &format!("border {}px", self.border));
        add(self.is_3d, "3D border");
        let color = self.color.filter(|c| *c != [0; 3]);
        let color = color.map(|c| format!("border color {}", color_text(Some(c))));
        parts.extend(color);
        parts.join(", ")
    }

    fn parse(value: &str) -> Result<Self, String> {
        let mut out = Self {
            height: None,
            scroll_bars: None,
            is_fixed: false,
            border: 0,
            is_3d: false,
            color: Some([0; 3]),
        };
        let mut seen = Vec::new();
        for part in value.split(',').map(str::trim) {
            let what = out.add(part)?;
            if seen.contains(&what) {
                return Err(format!("'{part}' does not fit what is in front of it"));
            }
            seen.push(what);
        }
        match seen.contains(&"height") {
            true => Ok(out),
            false => Err(format!(
                "the height is missing, such as '100px high', '30% high' or '{LIKE_CONTENTS}'"
            )),
        }
    }

    /// Returns what kind of property it is.
    fn add(&mut self, part: &str) -> Result<&'static str, String> {
        let number = |text: &str| -> Option<u16> {
            let is_plain = text.bytes().all(|b| b.is_ascii_digit());
            text.parse().ok().filter(|n| is_plain && *n > 0)
        };
        Ok(match part {
            LIKE_CONTENTS => "height",
            "scroll bars" | "no scroll bars" => {
                self.scroll_bars = Some(part == "scroll bars");
                "scroll bars"
            }
            "fixed size" => {
                self.is_fixed = true;
                "size"
            }
            "3D border" => {
                self.is_3d = true;
                "3D"
            }
            _ => {
                if let Some(height) = part.strip_suffix(" high") {
                    let pixels = height.strip_suffix("px").and_then(number);
                    let percent = height.strip_suffix('%').and_then(number);
                    let percent = percent.filter(|p| *p <= MOST_PERCENT);
                    let height = pixels.map(|n| (false, n)).or(percent.map(|n| (true, n)));
                    self.height = Some(height.ok_or_else(|| {
                        format!(
                            "'{part}' is no height; possible are pixels such as '100px high', \
                             1% to {MOST_PERCENT}% and '{LIKE_CONTENTS}'"
                        )
                    })?);
                    return Ok("height");
                }
                if let Some(color) = part.strip_prefix("border color ") {
                    let color = parse_color(color.trim()).flatten();
                    self.color = Some(color.ok_or_else(|| {
                        format!("'{part}': possible are colors such as red and #1f4e79")
                    })?);
                    return Ok("color");
                }
                let width = part.strip_prefix("border ");
                let width = width.and_then(|w| w.strip_suffix("px")).and_then(number);
                self.border = width.ok_or_else(|| {
                    format!(
                        "'{part}' is unknown; possible are a height, 'scroll bars', 'no scroll \
                         bars', 'fixed size', 'border 2px', '3D border' and 'border color red'"
                    )
                })?;
                "border"
            }
        })
    }

    /// The item with this look. Everything else in it stays.
    fn write(&self, old: &[u8]) -> Vec<u8> {
        let old = places(old).map(|places| (old.to_vec(), places));
        let (mut out, [set, header, rest]) = old.unwrap_or_else(|| {
            let digits: Vec<u8> = NEW.bytes().filter(u8::is_ascii_hexdigit).collect();
            let digit = |b: u8| char::from(b).to_digit(16).unwrap_or_default() as u8;
            let new: Vec<u8> = { digits.chunks(2) }
                .map(|pair| digit(pair[0]) << 4 | digit(pair[1]))
                .collect();
            let places = places(&new).expect("this is a frameset with two rows");
            (new, places)
        });
        let mut put = |at: usize, value: u16| {
            out[at..at + 2].copy_from_slice(&value.to_le_bytes());
        };
        put(set + SET_3D, self.is_3d.into());
        for at in SET_WIDTHS {
            put(set + at, self.border);
        }
        if let Some((is_percent, height)) = self.height {
            put(set + FIRST_ROW, if is_percent { PERCENT } else { PIXELS });
            put(set + FIRST_ROW + 2, height);
        }
        let scroll_bars = match self.scroll_bars {
            Some(true) => 1,
            Some(false) => 2,
            None => 3,
        };
        put(header + SCROLL_BARS, scroll_bars);
        if let Some([r, g, b]) = self.color {
            // Both frames have it.
            for frame in [header, rest] {
                put(frame + COLOR, EXACT);
                put(frame + COLOR + 2, u16::from_le_bytes([r, g]));
                put(frame + COLOR + 4, b.into());
            }
        }
        out[header + HAS_3D] = self.is_3d.into();
        out[header + IS_FIXED] = self.is_fixed.into();
        out
    }
}

/// What the text says about the item `$RegionFrameset`, which is not empty.
pub(crate) fn text(item: &[u8], is_like_contents: bool) -> String {
    let look = Look::read(item, is_like_contents);
    look.map_or(ViewOptions::UNKNOWN.to_owned(), |look| look.text())
}

/// The new item, and whether the area is as high as its contents.
pub(crate) fn item(value: &str, old: &[u8]) -> Result<(Vec<u8>, bool), String> {
    if value == NONE {
        return Ok((Vec::new(), false));
    }
    let mut look = Look::parse(value)?;
    let present = Look::read(old, false).and_then(|look| look.color);
    if places(old).is_some() && present.is_none() && look.color == Some([0; 3]) {
        // The text does not show this one, so it stays.
        look.color = None;
    }
    Ok((look.write(old), look.height.is_none()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_are_read_and_written() {
        let (usual, is_like_contents) = item(USUAL, &[]).unwrap();
        assert!(!is_like_contents);
        assert_eq!((usual.len(), &text(&usual, false)[..]), (264, USUAL));
        for value in [
            "30% high, scroll bars, fixed size, border 3px",
            "250px high, border 2px, 3D border, border color red",
            "as high as its contents, no scroll bars, border 1px, border color #1f4e79",
        ] {
            let (new, is_like_contents) = item(value, &usual).unwrap();
            assert_eq!(text(&new, is_like_contents), value);
            // The way back leaves nothing behind but the height that no longer counts.
            let (old, _) = item(USUAL, &new).unwrap();
            assert_eq!(old, usual, "{value}");
        }
        assert_eq!(item(NONE, &usual), Ok((Vec::new(), false)));
        assert_eq!(text(&usual[..100], false), ViewOptions::UNKNOWN);
    }

    #[test]
    fn mistakes_are_refused() {
        for value in [
            "no scroll bars",
            "0px high",
            "95% high",
            "10cm high",
            "100px high, 30% high",
            "100px high, border 0px",
            "100px high, border color bright",
            "100px high, scroll bars, no scroll bars",
            "100px high, round",
            "",
        ] {
            assert!(item(value, &[]).is_err(), "{value}");
        }
    }
}
