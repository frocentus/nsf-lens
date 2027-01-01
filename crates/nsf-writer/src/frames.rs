//! The arrangement of framesets: what their text shows, written back or as a new one.

use std::collections::HashSet;

use nsf_core::{
    color_number, encode_lmbcs, parse_color, walk_cd, Database, DesignSource, FontStyle, Frame,
    FrameArea, FrameCaption, FrameSet, FrameSize, Locale, Result, Timedate,
};

use crate::codes::{rich_text, same_text};
use crate::design::{add_own_items, design_changed, OwnItem};
use crate::edit::{check_version, find_note, next_time, refuse, store_in, u16_of, Image};
use crate::form_lines::compile_text;
use crate::links::{
    code_text, encode_link, formula_heading, frame_name, level, one_line, parse_link, plain_place,
    replace_formulas, set_choices, split_line, stored_formulas, Outcome, Section, Sections,
    FROM_FORMULA,
};
use crate::outline::replace_items;
use crate::record::Record;

/// The item with the frames.
pub(crate) const FRAMES: &str = "$FrameSet";
pub(crate) const WINDOW_TITLE: &str = "$WindowTitle";
pub(crate) const TYPE_FORMULA: u16 = 0x0600;
/// It is signed, and Notes sets the other bit as well.
pub(crate) const TITLE_FLAGS: u16 = 0x0009;
/// The heading of their section in the text.
const SECTION: &str = "frames";
const TITLE_HEADING: &str = "window title (formula)";
/// More than Notes can show.
const MAX_DEPTH: usize = 60;

const HEADER: u16 = 0xFFEF;
const SET: u16 = 0xFFF0;
const FRAME: u16 = 0xFFF1;
const LINK: u16 = 0xFFF6;

const NAME: &str = "name of the element";
const ELEMENT_KIND: &str = "kind of the element";
const CAPTION: &str = "caption";
const EVENTS: [&str; 3] = [NAME, ELEMENT_KIND, CAPTION];

// A set of frames.
const SET_BORDER_WIDTH: u32 = 4;
const SET_SPACING: u32 = 8;
const SET_BORDER_COLOR: u32 = 0x40;
const SET_SIZES: usize = 46;
const USUAL_BORDER_WIDTH: u16 = 7;
/// The kinds of a color: none, and one with red, green and blue.
const NO_COLOR: u16 = 5;
const EXACT_COLOR: u16 = 1;

// A frame.
const FRAME_HEADER: usize = 32;
const NO_BORDER: u32 = 1;
const MARGIN_WIDTH: u32 = 2;
const MARGIN_HEIGHT: u32 = 4;
const SCROLL_BARS: u32 = 0x10;
const CAPTION_TEXT: u32 = 0x20;
const CAPTION_ARROWS: u32 = 0x40;
const CAPTION_PERCENT: u32 = 0x80;
const INITIAL_FOCUS: u32 = 0x100;
/// In the word with the parts behind the names.
const HAS_CAPTION: u16 = 0x2000;
const HAS_COLORS: u16 = 0x4000;
const HAS_TYPEFACE: u16 = 0x1000;
const AUTOMATIC: u16 = 3;
/// White, and black letters in the usual font.
const USUAL_COLORS: [u8; 16] = [1, 0, 0xFF, 0xFF, 0xFF, 0, 1, 0, 0, 10, 1, 0, 0, 0, 0, 0];
const USUAL_FONT: &str = "sans-serif 10";
/// The number of a typeface that is given by its name.
const NAMED_FACE: u8 = 5;
const SIDES: [&str; 4] = ["top", "bottom", "left", "right"];

/// The frames that a frameset should have, and the title of its window.
#[derive(Debug, Clone)]
pub struct FrameChanges {
    /// Each set in front of what is in it.
    areas: Vec<AreaChange>,
    /// If it is different: the new formula, or that there is none.
    title: Option<Option<String>>,
}

#[derive(Debug, Clone)]
struct AreaChange {
    /// The number of the area that it was, from 0, and what the text shows of it.
    old: Option<(usize, FrameArea)>,
    new: FrameArea,
    /// The number of the set that it is in.
    parent: Option<usize>,
    /// Formulas that are added, changed or removed.
    formulas: Vec<(&'static str, Option<String>)>,
}

/// A line such as `frame Left, view "All"`. Sets have no areas here.
#[derive(Debug, Clone)]
struct Line {
    at: usize,
    depth: usize,
    /// Without the spaces in front of it.
    text: String,
    area: FrameArea,
    parent: Option<usize>,
}

impl Line {
    fn frame(&self) -> Option<&Frame> {
        match &self.area {
            FrameArea::Frame(frame) => Some(frame),
            FrameArea::Set(_) => None,
        }
    }

    /// In headings of formulas.
    fn place(&self) -> Option<String> {
        let name = &self.frame()?.name;
        Some(one_line(&format!("frame {name}")))
    }
}

/// What is different in the edited text of a frameset.
pub(crate) fn take_frames(source: &DesignSource, edited: &str) -> Outcome<Option<FrameChanges>> {
    let before = source.text(None);
    if same_text(&before, edited) {
        return Ok(None);
    }
    let old = Sections::read(&before, SECTION)?;
    let new = Sections::read(edited, SECTION)?;
    let old_lines = match &source.frames {
        Some(frames) => {
            let mut areas = Vec::new();
            flatten(frames, 0, None, &mut areas);
            areas
        }
        None => return Err("the frames could not be read, so they cannot be changed".into()),
    };
    let texts = old.lines.as_deref().unwrap_or_default();
    if texts.len() != old_lines.len() {
        return Err("the frames could not be read, so they cannot be changed".into());
    }
    let old_lines: Vec<Line> = old_lines
        .into_iter()
        .zip(texts)
        .map(|((depth, parent, area), (at, text))| Line {
            at: *at,
            depth,
            text: text.trim().to_owned(),
            area,
            parent,
        })
        .collect();
    let new_lines = read_lines(new.lines_after(&old, SECTION)?, &old_lines)?;
    let found = match_lines(&old_lines, &new_lines);
    check_captions(&new_lines, |n| found[n].map(|at| (at, &old_lines[..])))?;

    let (old_formulas, old_rest) = assign(&old.codes, &old_lines, None)?;
    let (new_formulas, new_rest) = assign(&new.codes, &new_lines, Some((&old_lines, &found)))?;
    let same =
        |a: &&Section<'_>, b: &&Section<'_>| a.heading == b.heading && same_text(&a.text, &b.text);
    let title = |rest: &[&Section<'_>]| -> Outcome<Option<String>> {
        let title = rest.iter().find(|s| s.heading == TITLE_HEADING);
        title.map(|s| code_text(s)).transpose()
    };
    let others = |rest: &[&Section<'_>]| -> Vec<usize> {
        let rest = rest.iter().enumerate();
        let others = rest.filter(|(_, s)| s.heading != TITLE_HEADING);
        others.map(|(i, _)| i).collect()
    };
    let (old_others, new_others) = (others(&old_rest), others(&new_rest));
    for (i, at) in new_others.iter().enumerate() {
        let section = &new_rest[*at];
        let before = old_others.get(i).map(|n| &old_rest[*n]);
        if !before.is_some_and(|before| same(before, section)) {
            return Err(format!(
                "line {}: the section '{}' is none that a frameset can have here",
                section.at, section.heading
            ));
        }
    }
    if new_others.len() < old_others.len() {
        let missing = &old_rest[old_others[new_others.len()]].heading;
        return Err(format!("the section '{missing}' is missing"));
    }
    let titles = [title(&old_rest)?, title(&new_rest)?];
    let is_same = match &titles {
        [Some(old), Some(new)] => same_text(old, new),
        [old, new] => old.is_none() && new.is_none(),
    };
    let [_, new_title] = titles;

    let mut areas = changes(&old_lines, &new_lines, &found);
    for (n, area) in areas.iter_mut().enumerate() {
        for event in EVENTS {
            let of = |formulas: &[Formula]| {
                let mut own = formulas.iter().filter(|f| f.area == n && f.event == event);
                own.next().map(|f| f.text.clone())
            };
            let before = found[n].and_then(|old| {
                let mut own = old_formulas.iter();
                own.find(|f| f.area == old && f.event == event)
                    .map(|f| &f.text)
            });
            match (before, of(&new_formulas)) {
                (Some(before), Some(new)) if same_text(before, &new) => {}
                (None, None) => {}
                (_, new) => area.formulas.push((event, new)),
            }
        }
        // What cannot be read has no section, but it stays.
        let old = area.old.as_ref().map(|o| &o.1);
        let is_unread = |event| {
            let was = found[n].is_some_and(|old| {
                let mut own = old_formulas.iter();
                own.any(|f| f.area == old && f.event == event)
            });
            !was && contents(old) == contents(Some(&area.new))
        };
        check(&new_lines[n], n, &new_formulas, &area.formulas, &is_unread)?;
    }
    let same_areas = areas.len() == old_lines.len()
        && areas.iter().enumerate().all(|(n, area)| {
            let old = area.old.as_ref();
            area.formulas.is_empty()
                && old.is_some_and(|(at, old)| *at == n && *old == area.new)
                && old_lines[n].depth == new_lines[n].depth
        });
    Ok((!same_areas || !is_same).then_some(FrameChanges {
        areas,
        title: (!is_same).then_some(new_title),
    }))
}

/// The frames in the text of a frameset that does not exist yet.
pub(crate) fn new_frames(sections: &Sections<'_>) -> Outcome<FrameChanges> {
    let lines = sections.lines.as_deref();
    let lines = read_lines(lines.unwrap_or_default(), &[])?;
    check_captions(&lines, |_| None)?;
    let found = vec![None; lines.len()];
    let (formulas, rest) = assign(&sections.codes, &lines, None)?;
    if let Some(other) = rest.iter().find(|s| s.heading != TITLE_HEADING) {
        return Err(format!(
            "line {}: the section '{}' is none that a frameset can have here",
            other.at, other.heading
        ));
    }
    let title = rest.first().map(|s| code_text(s)).transpose()?;
    let mut areas = changes(&[], &lines, &found);
    for (n, area) in areas.iter_mut().enumerate() {
        let own = formulas.iter().filter(|f| f.area == n);
        area.formulas = own.map(|f| (f.event, Some(f.text.clone()))).collect();
        check(&lines[n], n, &formulas, &area.formulas, &|_| false)?;
    }
    Ok(FrameChanges {
        areas,
        title: Some(title),
    })
}

fn changes(old: &[Line], new: &[Line], found: &[Option<usize>]) -> Vec<AreaChange> {
    let new = new.iter().zip(found);
    new.map(|(line, found)| AreaChange {
        old: found.map(|n| (n, old[n].area.clone())),
        new: line.area.clone(),
        parent: line.parent,
        formulas: Vec::new(),
    })
    .collect()
}

fn contents(area: Option<&FrameArea>) -> Option<&nsf_core::ElementLink> {
    match area {
        Some(FrameArea::Frame(frame)) => frame.contents.as_ref(),
        _ => None,
    }
}

/// All areas with their depth and the number of the set around them.
fn flatten(
    set: &FrameSet,
    depth: usize,
    parent: Option<usize>,
    out: &mut Vec<(usize, Option<usize>, FrameArea)>,
) {
    let number = out.len();
    let alone = FrameSet {
        areas: Vec::new(),
        ..set.clone()
    };
    out.push((depth, parent, FrameArea::Set(alone)));
    for area in &set.areas {
        match area {
            FrameArea::Set(set) => flatten(set, depth + 1, Some(number), out),
            frame => out.push((depth + 1, Some(number), frame.clone())),
        }
    }
}

/// A formula of an area.
struct Formula {
    area: usize,
    event: &'static str,
    text: String,
}

/// Finds the frames that the formulas belong to. Frames with the same name, or without
/// one, have them in their order. `before` has the frames under their old names.
#[allow(clippy::type_complexity)]
fn assign<'s, 'a>(
    sections: &'s [Section<'a>],
    lines: &[Line],
    before: Option<(&[Line], &[Option<usize>])>,
) -> Outcome<(Vec<Formula>, Vec<&'s Section<'a>>)> {
    let mut out: Vec<Formula> = Vec::new();
    let mut rest: Vec<&Section<'_>> = Vec::new();
    for section in sections {
        let Some((place, event)) = formula_heading(section.heading, &EVENTS) else {
            if rest.iter().any(|s| s.heading == section.heading) && section.heading == TITLE_HEADING
            {
                return Err(format!(
                    "line {}: the section '{}' is there twice",
                    section.at, section.heading
                ));
            }
            rest.push(section);
            continue;
        };
        let places = [one_line(place), plain_place(place)];
        let own = |lines: &[Line]| -> Vec<usize> {
            let named = lines.iter().enumerate();
            let named = named.filter(|(_, l)| l.place().is_some_and(|p| places.contains(&p)));
            named.map(|(n, _)| n).collect()
        };
        let mut all = own(lines);
        if let (true, Some((old, found))) = (all.is_empty(), before) {
            let old = own(old);
            let new = (0..found.len()).filter(|n| found[*n].is_some_and(|o| old.contains(&o)));
            all = new.collect();
        }
        let is_free = |n: &usize| !out.iter().any(|f| f.area == *n && f.event == event);
        let needs = |n: &usize| match lines[*n].frame() {
            Some(frame) if event == CAPTION => frame.caption.as_ref().is_some_and(|c| c.has_text),
            Some(frame) => frame.contents.as_ref().is_some_and(|c| c.is_formula),
            None => false,
        };
        // The kind belongs to the frame that has just got its name.
        let last = out
            .last()
            .filter(|f| event == ELEMENT_KIND && f.event == NAME);
        let last = last.map(|f| f.area).filter(|n| all.contains(n));
        let free: Vec<usize> = all.into_iter().filter(is_free).collect();
        let area = last.or_else(|| free.iter().copied().find(|n| needs(n)));
        let Some(area) = area.or_else(|| free.first().copied()) else {
            return Err(format!(
                "line {}: the section '{}' belongs to no frame, or is there twice",
                section.at, section.heading
            ));
        };
        out.push(Formula {
            area,
            event,
            text: code_text(section)?,
        });
    }
    Ok((out, rest))
}

/// Notes shows captions at every side. Designer only keeps those at a border to another
/// frame of the same set, and removes or moves the others when it saves the frameset.
fn check_captions<'a>(
    lines: &'a [Line],
    before: impl Fn(usize) -> Option<(usize, &'a [Line])>,
) -> Outcome<()> {
    for (n, line) in lines.iter().enumerate() {
        let Some(detail) = caption_fault(lines, n) else {
            continue;
        };
        // What was like this before stays possible.
        let shown = |line: &Line| {
            let caption = line.frame().and_then(|f| f.caption.as_ref());
            caption.map(|c| (c.has_text, c.has_arrows, c.side))
        };
        let was_there = before(n).is_some_and(|(at, old)| {
            caption_fault(old, at).is_some() && shown(&old[at]) == shown(line)
        });
        if !was_there {
            return Err(format!("line {}: {detail}", line.at));
        }
    }
    Ok(())
}

/// Why Designer would not keep the caption of a frame.
fn caption_fault(lines: &[Line], number: usize) -> Option<String> {
    let line = &lines[number];
    let caption = line.frame()?.caption.as_ref()?;
    let parent = line.parent?;
    let FrameArea::Set(set) = &lines[parent].area else {
        return None;
    };
    let siblings = lines[..number].iter().filter(|l| l.parent == line.parent);
    let index = siblings.count();
    let columns = set.columns.len().max(1);
    let (row, column) = (index / columns, index % columns);
    let sides = [
        ("top", row > 0),
        ("bottom", row + 1 < set.rows.len()),
        ("left", column > 0),
        ("right", column + 1 < columns),
    ];
    let possible = sides.iter().filter(|(side, is_border)| {
        *is_border && (!caption.has_text || matches!(*side, "top" | "bottom"))
    });
    let possible: Vec<&str> = possible.map(|(side, _)| *side).collect();
    if possible.contains(&caption.side) {
        return None;
    }
    let what = if caption.has_text {
        "a caption with a text needs a frame above or below it in the same 'rows'"
    } else {
        "arrows need the border to another frame of the same 'rows' or 'columns'"
    };
    Some(match possible[..] {
        [] => format!("{what}, so this frame can have none"),
        _ => format!("{what}, here at the {}", possible.join(" or ")),
    })
}

/// Do the formulas fit the line?
fn check(
    line: &Line,
    number: usize,
    formulas: &[Formula],
    changed: &[(&'static str, Option<String>)],
    is_unread: &dyn Fn(&'static str) -> bool,
) -> Outcome<()> {
    let has = |event| {
        formulas
            .iter()
            .any(|f| f.area == number && f.event == event)
    };
    let Some(frame) = line.frame() else {
        return Ok(());
    };
    let is_formula = frame.contents.as_ref().is_some_and(|c| c.is_formula);
    let is_new_caption = changed.iter().any(|c| c.0 == CAPTION && c.1.is_some());
    let has_text = frame.caption.as_ref().is_some_and(|c| c.has_text);
    let detail = match (has(NAME), is_formula) {
        (true, false) => {
            format!("the formula '{NAME}' needs a kind in the line, as in 'page {FROM_FORMULA}'")
        }
        (false, true) if !is_unread(NAME) => {
            format!("the section '{}, {NAME} (formula)' is missing", place(line))
        }
        (false, false) if has(ELEMENT_KIND) => {
            format!("the formula '{ELEMENT_KIND}' needs the formula '{NAME}'")
        }
        _ if is_new_caption && !has_text => {
            "the formula 'caption' needs 'caption at the top' or the like in the line".to_owned()
        }
        _ => return Ok(()),
    };
    Err(format!("line {}: {detail}", line.at))
}

fn place(line: &Line) -> String {
    line.place().unwrap_or_default()
}

fn read_lines(lines: &[(usize, &str)], old: &[Line]) -> Outcome<Vec<Line>> {
    let mut out: Vec<Line> = Vec::new();
    // The sets around the line, with the number of areas that are still missing.
    let mut open: Vec<(usize, usize)> = Vec::new();
    for (at, line) in lines {
        let fail = |detail: String| format!("line {at}: {detail}");
        let (depth, text) = level(line).map_err(fail)?;
        let known = old.iter().find(|o| o.text == text);
        let area = match known {
            Some(known) => known.area.clone(),
            None => read_area(text).map_err(fail)?,
        };
        while let Some((set, 0)) = open.last() {
            if depth > out[*set].depth {
                return Err(fail(format!(
                    "the set of frames in line {} has fewer rows and columns than this",
                    out[*set].at
                )));
            }
            open.pop();
        }
        let parent = match open.last_mut() {
            Some((set, missing)) => {
                if depth != out[*set].depth + 1 {
                    return Err(fail(format!(
                        "line {} still has room for {missing} frame(s), each with 4 more spaces in \
                         front than that line",
                        out[*set].at
                    )));
                }
                *missing -= 1;
                Some(*set)
            }
            None if out.is_empty() && depth == 0 => None,
            None if out.is_empty() => {
                return Err(fail("the first line has no spaces in front".into()))
            }
            None => {
                return Err(fail(
                    "the first line already has as many frames as rows and columns".into(),
                ))
            }
        };
        if parent.is_none() && matches!(area, FrameArea::Frame(_)) {
            return Err(fail(
                "the first line has the rows and columns, as in 'columns 200px *'".into(),
            ));
        }
        if depth > MAX_DEPTH {
            return Err(fail("there are too many sets inside of each other".into()));
        }
        if let FrameArea::Set(set) = &area {
            open.push((out.len(), set.rows.len() * set.columns.len()));
        }
        out.push(Line {
            at: *at,
            depth,
            text: text.to_owned(),
            area,
            parent,
        });
    }
    if let Some((set, missing)) = open.iter().find(|o| o.1 > 0) {
        return Err(format!(
            "line {}: {missing} frame(s) are missing below this line",
            out[*set].at
        ));
    }
    if out.is_empty() {
        return Err(format!("the section '{SECTION}' has no lines"));
    }
    Ok(out)
}

fn read_area(text: &str) -> Outcome<FrameArea> {
    let parts = split_line(text)?;
    let is_frame = parts[0] == "frame" || parts[0].starts_with("frame ");
    match is_frame {
        true => read_frame(&parts).map(FrameArea::Frame),
        false => read_set(&parts).map(FrameArea::Set),
    }
}

fn size(text: &str) -> Outcome<FrameSize> {
    let fail = || format!("'{text}' is no size; possible are such as 200px, 30%, * and 2*");
    let number = |digits: &str| {
        let is_plain = digits.bytes().all(|b| b.is_ascii_digit());
        digits.parse::<u16>().ok().filter(|_| is_plain)
    };
    let size = if text == "*" {
        Some(FrameSize::Relative(1))
    } else if let Some(digits) = text.strip_suffix("px") {
        number(digits).map(FrameSize::Pixels)
    } else if let Some(digits) = text.strip_suffix('%') {
        let percent = number(digits).filter(|n| *n <= 100);
        percent.map(FrameSize::Percent)
    } else {
        let number = text.strip_suffix('*').and_then(number);
        number.filter(|n| *n > 0).map(FrameSize::Relative)
    };
    size.ok_or_else(fail)
}

fn pixels(text: &str) -> Outcome<u16> {
    match size(text) {
        Ok(FrameSize::Pixels(n)) => Ok(n),
        _ => Err(format!("'{text}' is no size in pixels, such as 5px")),
    }
}

fn exact_color(text: &str) -> Outcome<[u8; 3]> {
    let color = parse_color(text).flatten();
    color.ok_or_else(|| format!("'{text}' is no color; possible are such as red and #1f4e79"))
}

/// Notes each kind of property once.
fn once(seen: &mut HashSet<&'static str>, what: &'static str, part: &str) -> Outcome<()> {
    match seen.insert(what) {
        true => Ok(()),
        false => Err(format!("'{part}' does not fit what is in front of it")),
    }
}

fn read_set(parts: &[&str]) -> Outcome<FrameSet> {
    let one = vec![FrameSize::Relative(1)];
    let mut out = FrameSet {
        rows: one.clone(),
        columns: one,
        border_width: None,
        border_color: None,
        spacing: 0,
        areas: Vec::new(),
    };
    let mut seen = HashSet::new();
    for part in parts {
        let (name, value) = part.split_once(' ').unwrap_or((part, ""));
        let sizes = || -> Outcome<Vec<FrameSize>> {
            let sizes: Vec<_> = value.split_whitespace().map(size).collect::<Outcome<_>>()?;
            match sizes.is_empty() {
                true => Err(format!("'{part}' has no sizes, as in '{name} 200px *'")),
                false => Ok(sizes),
            }
        };
        match name {
            "rows" => {
                once(&mut seen, "rows", part)?;
                out.rows = sizes()?;
            }
            "columns" => {
                once(&mut seen, "columns", part)?;
                out.columns = sizes()?;
            }
            "spacing" => {
                once(&mut seen, "spacing", part)?;
                out.spacing = pixels(value)?;
            }
            "border" => match value.strip_prefix("color ") {
                Some(color) => {
                    once(&mut seen, "color", part)?;
                    out.border_color = Some(exact_color(color)?);
                }
                None => {
                    once(&mut seen, "border", part)?;
                    out.border_width = Some(pixels(value)?);
                }
            },
            _ => {
                return Err(format!(
                    "'{part}' is not understood; a line begins with 'frame', 'rows' or 'columns', \
                     and a set of frames can have 'spacing 5px', 'border 3px' and 'border color \
                     #1f4e79'"
                ))
            }
        }
    }
    if out.rows.len() > 1 && out.columns.len() > 1 {
        return Err(
            "Notes only divides an area into rows or into columns; for both, one of the rows gets \
             a line such as 'columns 200px *' instead of a frame"
                .into(),
        );
    }
    if !seen.contains("rows") && !seen.contains("columns") {
        return Err("the rows or columns are missing, as in 'columns 200px *'".into());
    }
    Ok(out)
}

fn read_frame(parts: &[&str]) -> Outcome<Frame> {
    let name = parts[0].strip_prefix("frame").unwrap_or_default().trim();
    let mut out = Frame {
        name: frame_name(name)?,
        target: String::new(),
        contents: None,
        scroll_bars: None,
        resizable: true,
        border: false,
        margin_width: None,
        margin_height: None,
        initial_focus: false,
        hides_action_bar: false,
        hides_header: false,
        simple_appearance: false,
        caption: None,
    };
    let mut seen = HashSet::new();
    let (mut open, mut font, mut background) = (None, None, None);
    for part in &parts[1..] {
        if let Some(target) = part.strip_prefix("links open in ") {
            once(&mut seen, "target", part)?;
            out.target = frame_name(target.trim())?;
        } else if *part == "gets the focus" {
            once(&mut seen, "focus", part)?;
            out.initial_focus = true;
        } else if *part == "no action bar" {
            once(&mut seen, "action bar", part)?;
            out.hides_action_bar = true;
        } else if *part == "no header" {
            once(&mut seen, "header", part)?;
            out.hides_header = true;
        } else if *part == "simple appearance" {
            once(&mut seen, "appearance", part)?;
            out.simple_appearance = true;
        } else if *part == "scroll bars" || *part == "no scroll bars" {
            once(&mut seen, "scroll bars", part)?;
            out.scroll_bars = Some(*part == "scroll bars");
        } else if *part == "fixed size" {
            once(&mut seen, "size", part)?;
            out.resizable = false;
        } else if *part == "3D border" {
            once(&mut seen, "border", part)?;
            out.border = true;
        } else if let Some(width) = part.strip_prefix("margin width ") {
            once(&mut seen, "margin width", part)?;
            out.margin_width = Some(pixels(width)?);
        } else if let Some(height) = part.strip_prefix("margin height ") {
            once(&mut seen, "margin height", part)?;
            out.margin_height = Some(pixels(height)?);
        } else if let Some(size_text) = part.strip_prefix("opens to ") {
            once(&mut seen, "open", part)?;
            open = match size(size_text)? {
                FrameSize::Relative(_) | FrameSize::Pixels(0) | FrameSize::Percent(0) => {
                    return Err(format!("'{part}' needs a size such as 200px or 30%"))
                }
                size => Some(size),
            };
        } else if let Some(text) = part.strip_prefix("caption font ") {
            once(&mut seen, "font", part)?;
            let inner = text
                .strip_prefix('(')
                .and_then(|t| t.strip_suffix(')'))
                .ok_or_else(|| {
                    format!("'{part}': the font is in parentheses, as in '(Arial 9, bold)'")
                })?;
            let read = FontStyle::parse(inner)?;
            if read.color.is_none() {
                return Err(format!("'{part}': a caption cannot have the system color"));
            }
            font = Some(read);
        } else if let Some(color) = part.strip_prefix("caption background ") {
            once(&mut seen, "background", part)?;
            background = Some(exact_color(color)?);
        } else if let Some(caption) = read_caption(part) {
            once(&mut seen, "caption", part)?;
            out.caption = Some(caption);
        } else if let Some(link) = parse_link(part)? {
            once(&mut seen, "contents", part)?;
            if ["image", "icon"].contains(&link.kind) {
                return Err(format!("'{part}': a frame cannot show this"));
            }
            out.contents = Some(link);
        } else {
            return Err(format!(
                "'{part}' is not understood; possible are a design element such as 'view \"All\"', \
                 'URL \"…\"', 'links open in …', 'gets the focus', 'no \
                 action bar', 'no header', 'simple appearance', 'scroll bars', 'no scroll \
                 bars', 'fixed size', '3D border', 'margin width 5px', 'margin height 5px', \
                 'caption at the top', 'arrows at the left', 'caption and arrows at the bottom', \
                 'opens to 30%', 'caption font (Arial 9, bold)' and 'caption background #1f4e79'"
            ));
        }
    }
    if out.contents.is_none() && choices(&out).contains(&true) {
        return Err(
            "'no action bar', 'no header' and 'simple appearance' need a design element in the line"
                .into(),
        );
    }
    match &mut out.caption {
        Some(caption) => {
            caption.open = open;
            caption.font = font;
            caption.background = background;
        }
        None if open.is_some() || font.is_some() || background.is_some() => {
            return Err(
                "the size, font and color of a caption need 'caption at the top' or the like"
                    .into(),
            )
        }
        None => {}
    }
    Ok(out)
}

fn choices(frame: &Frame) -> [bool; 3] {
    [
        frame.hides_action_bar,
        frame.hides_header,
        frame.simple_appearance,
    ]
}

/// Such as `caption and arrows centered at the top`.
fn read_caption(part: &str) -> Option<FrameCaption> {
    let (shown, side) = part.split_once(" at the ")?;
    let (shown, centered) = match shown.strip_suffix(" centered") {
        Some(shown) => (shown, true),
        None => (shown, false),
    };
    let (has_text, has_arrows) = match shown {
        "caption and arrows" => (true, true),
        "caption" => (true, false),
        "arrows" => (false, true),
        _ => return None,
    };
    Some(FrameCaption {
        has_text,
        has_arrows,
        side: SIDES.into_iter().find(|s| *s == side)?,
        centered,
        open: None,
        font: None,
        background: None,
    })
}

/// Which area each line was before: the frame with the same name or the same line. When
/// there are as many as before, those that are left stay where they are.
fn match_lines(old: &[Line], new: &[Line]) -> Vec<Option<usize>> {
    let mut found: Vec<Option<usize>> = vec![None; new.len()];
    let mut used = vec![false; old.len()];
    let mut pass = |fits: &dyn Fn(usize, usize) -> bool| {
        for (n, found) in found.iter_mut().enumerate() {
            if found.is_none() {
                *found = (0..old.len()).find(|o| !used[*o] && fits(*o, n));
                if let Some(o) = found {
                    used[*o] = true;
                }
            }
        }
    };
    let is_set = |line: &Line| line.frame().is_none();
    let order = |lines: &[Line], n: usize| {
        let kind = is_set(&lines[n]);
        lines[..n].iter().filter(|l| is_set(l) == kind).count()
    };
    let count = |lines: &[Line], kind: bool| lines.iter().filter(|l| is_set(l) == kind).count();
    let name = |line: &Line| line.frame().map(|f| f.name.clone()).unwrap_or_default();
    // The set around all others is always the same.
    pass(&|o, n| o == 0 && n == 0);
    pass(&|o, n| old[o].text == new[n].text && order(old, o) == order(new, n));
    pass(&|o, n| old[o].text == new[n].text);
    pass(&|o, n| !name(&old[o]).is_empty() && name(&old[o]) == name(&new[n]));
    pass(&|o, n| {
        let kind = is_set(&new[n]);
        let is_near = is_set(&old[o]) == kind && order(old, o) == order(new, n);
        is_near && count(old, kind) == count(new, kind)
    });
    found
}

/// An area as it is stored.
#[derive(Debug, Clone)]
struct RawArea {
    signature: u16,
    body: Vec<u8>,
    /// The records behind it: what a frame shows, and attributes for HTML.
    behind: Vec<(u16, Vec<u8>)>,
}

/// What is in front of all areas, and the areas.
type RawAreas = (Vec<(u16, Vec<u8>)>, Vec<RawArea>);

fn read_areas(items: &[Vec<u8>]) -> Option<RawAreas> {
    let mut front = Vec::new();
    let mut areas: Vec<RawArea> = Vec::new();
    for item in items {
        let walk = walk_cd(item);
        if walk.unread > 0 {
            return None;
        }
        for record in walk.records {
            let (signature, body) = (record.signature, record.body.to_vec());
            // Only these are written back.
            if signature >> 8 != 0xFF {
                return None;
            }
            match (signature, areas.last_mut()) {
                (SET | FRAME, _) => areas.push(RawArea {
                    signature,
                    body,
                    behind: Vec::new(),
                }),
                (_, Some(area)) => area.behind.push((signature, body)),
                (_, None) => front.push((signature, body)),
            }
        }
    }
    Some((front, areas))
}

fn put_record(out: &mut Vec<u8>, signature: u16, body: &[u8]) -> Outcome<()> {
    let size = u16::try_from(body.len() + 4).map_err(|_| "a formula is too long")?;
    out.extend(signature.to_le_bytes());
    out.extend(size.to_le_bytes());
    out.extend(body);
    out.resize(out.len().next_multiple_of(2), 0);
    Ok(())
}

fn put(body: &mut [u8], at: usize, value: u16) {
    body[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn set_flag(body: &mut [u8], flag: u32, on: bool) {
    for (byte, flag) in body.iter_mut().zip(flag.to_le_bytes()) {
        *byte = if on { *byte | flag } else { *byte & !flag };
    }
}

type Compile<'a> = &'a dyn Fn(&str) -> Outcome<Vec<u8>>;

impl FrameChanges {
    pub(crate) fn title(&self) -> Option<Option<&str>> {
        self.title.as_ref().map(|t| t.as_deref())
    }

    /// The rich text with these frames. `old` has the items from before, if there are some.
    pub(crate) fn rich_text(&self, old: &[Vec<u8>], compile: Compile<'_>) -> Outcome<Vec<u8>> {
        let (mut front, old) = match old {
            [] => {
                let mut header = vec![0; 20];
                header[0] = 2;
                (vec![(HEADER, header)], Vec::new())
            }
            _ => read_areas(old).ok_or("the frames are stored in an unknown way")?,
        };
        let mut areas: Vec<RawArea> = Vec::new();
        for (n, change) in self.areas.iter().enumerate() {
            let before = change.old.as_ref().map(|(at, _)| old.get(*at));
            let is_set = matches!(change.new, FrameArea::Set(_));
            let signature = if is_set { SET } else { FRAME };
            let mut area = match before {
                Some(Some(area)) if area.signature == signature => area.clone(),
                Some(_) => return Err("the frames are stored in an unknown way".into()),
                None => RawArea {
                    signature,
                    body: if is_set { new_set() } else { new_frame() },
                    behind: Vec::new(),
                },
            };
            let fail = |detail| match &change.new {
                FrameArea::Frame(frame) => format!("frame {}: {detail}", frame.name),
                FrameArea::Set(_) => format!("frames in area {}: {detail}", n + 1),
            };
            match &change.new {
                FrameArea::Set(set) => {
                    let old = match &change.old {
                        Some((_, FrameArea::Set(old))) => Some(old),
                        _ => None,
                    };
                    apply_set(&mut area.body, old, set)
                        .ok_or_else(|| fail("too many rows".into()))?;
                }
                FrameArea::Frame(_) => {
                    let color = |body: &[u8]| body.get(40..43).map(<[u8]>::to_vec);
                    let around = change.parent.and_then(|p| areas.get(p));
                    let around = around.and_then(|set| color(&set.body));
                    area.apply_frame(change, around.as_deref(), compile)
                        .map_err(fail)?;
                }
            }
            areas.push(area);
        }
        let count = u16::try_from(areas.len()).map_err(|_| "there are too many frames")?;
        for (signature, body) in &mut front {
            if *signature == HEADER && body.len() >= 4 {
                put(body, 2, count);
            }
        }
        let mut out = Vec::new();
        for (signature, body) in &front {
            put_record(&mut out, *signature, body)?;
        }
        for area in &areas {
            put_record(&mut out, area.signature, &area.body)?;
            for (signature, body) in &area.behind {
                put_record(&mut out, *signature, body)?;
            }
        }
        Ok(out)
    }
}

/// A set as Notes makes it, without rows, columns and spacing.
fn new_set() -> Vec<u8> {
    let mut out = vec![0; SET_SIZES];
    put(&mut out, 4, 1);
    put(&mut out, 10, USUAL_BORDER_WIDTH);
    put(&mut out, 12, USUAL_BORDER_WIDTH);
    put(&mut out, 18, 5);
    put(&mut out, 24, 5);
    put(&mut out, 38, NO_COLOR);
    out
}

/// A frame as Notes makes it, with a border and without a name.
fn new_frame() -> Vec<u8> {
    let mut out = vec![0; FRAME_HEADER];
    put(&mut out, 4, HAS_COLORS);
    out[6] = 1;
    put(&mut out, 8, AUTOMATIC);
    put(&mut out, 10, 1);
    put(&mut out, 12, 1);
    put(&mut out, 24, EXACT_COLOR);
    out.extend(USUAL_COLORS);
    out
}

fn apply_set(body: &mut Vec<u8>, old: Option<&FrameSet>, new: &FrameSet) -> Option<()> {
    if old == Some(new) {
        return Some(());
    }
    if old.map(|o| (&o.rows, &o.columns)) != Some((&new.rows, &new.columns)) {
        let before = 4 * (u16_of(body, 30) + u16_of(body, 32));
        let mut sizes = Vec::new();
        for size in new.rows.iter().chain(&new.columns) {
            let (kind, value) = match size {
                FrameSize::Pixels(value) => (1u16, value),
                FrameSize::Percent(value) => (2, value),
                FrameSize::Relative(value) => (3, value),
            };
            sizes.extend(kind.to_le_bytes());
            sizes.extend(value.to_le_bytes());
        }
        let end = body.len().min(SET_SIZES + before);
        body.splice(SET_SIZES..end, sizes);
        put(body, 30, u16::try_from(new.rows.len()).ok()?);
        put(body, 32, u16::try_from(new.columns.len()).ok()?);
    }
    if old.map(|o| o.spacing) != Some(new.spacing) {
        set_flag(body, SET_SPACING, new.spacing > 0);
        put(body, 14, new.spacing);
        put(body, 16, new.spacing);
    }
    if old.map(|o| o.border_width) != Some(new.border_width) {
        let width = new.border_width.unwrap_or(USUAL_BORDER_WIDTH);
        set_flag(body, SET_BORDER_WIDTH, new.border_width.is_some());
        put(body, 10, width);
        put(body, 12, width);
    }
    if old.map(|o| o.border_color) != Some(new.border_color) {
        set_flag(body, SET_BORDER_COLOR, new.border_color.is_some());
        let kind = new.border_color.map_or(NO_COLOR, |_| EXACT_COLOR);
        put(body, 38, kind);
        body[40..43].copy_from_slice(&new.border_color.unwrap_or_default());
    }
    Some(())
}

/// What is behind the header of a frame.
struct FrameParts {
    name: Vec<u8>,
    target: Vec<u8>,
    /// The formula, and the side, the alignment and the size.
    caption: Option<(Vec<u8>, [u8; 6])>,
    colors: Option<[u8; 16]>,
    /// With its length in front.
    typeface: Vec<u8>,
    rest: Vec<u8>,
}

impl FrameParts {
    fn read(body: &[u8]) -> Option<Self> {
        let head = body.get(..FRAME_HEADER)?;
        let parts = u16_of(head, 4) as u16;
        let mut rest = &body[FRAME_HEADER..];
        let mut take = |len: usize| {
            let part = rest.get(..len)?;
            rest = &rest[len..];
            Some(part.to_vec())
        };
        let name = take(u16_of(head, 18))?;
        let target = take(u16_of(head, 22))?;
        let caption = match parts & HAS_CAPTION {
            0 => None,
            _ => {
                let len = u16_of(&take(2)?, 0);
                Some((take(len)?, take(6)?.try_into().ok()?))
            }
        };
        let colors = match parts & HAS_COLORS {
            0 => None,
            _ => Some(take(16)?.try_into().ok()?),
        };
        let typeface = match parts & HAS_TYPEFACE {
            0 => Vec::new(),
            _ => {
                let len = take(2)?;
                [len.clone(), take(u16_of(&len, 0))?].concat()
            }
        };
        Some(Self {
            name,
            target,
            caption,
            colors,
            typeface,
            rest: rest.to_vec(),
        })
    }

    fn write(&self, body: &mut Vec<u8>) -> Outcome<()> {
        let size = |part: &[u8]| {
            u16::try_from(part.len()).map_err(|_| "a name or formula is too long".to_owned())
        };
        let mut parts = u16_of(body, 4) as u16 & !(HAS_CAPTION | HAS_COLORS | HAS_TYPEFACE);
        let mut out = [&self.name[..], &self.target].concat();
        if let Some((formula, place)) = &self.caption {
            parts |= HAS_CAPTION;
            out.extend(size(formula)?.to_le_bytes());
            out.extend(formula);
            out.extend(place);
        }
        if let Some(colors) = &self.colors {
            parts |= HAS_COLORS;
            out.extend(colors);
        }
        if !self.typeface.is_empty() {
            parts |= HAS_TYPEFACE;
            out.extend(&self.typeface);
        }
        out.extend(&self.rest);
        put(body, 4, parts);
        put(body, 18, size(&self.name)?);
        put(body, 22, size(&self.target)?);
        body.truncate(FRAME_HEADER);
        body.extend(out);
        Ok(())
    }

    fn colors(&mut self) -> &mut [u8; 16] {
        self.colors.get_or_insert(USUAL_COLORS)
    }

    fn set_font(&mut self, old: Option<&FontStyle>, new: &FontStyle) -> Outcome<()> {
        let color = new.color.ok_or("a caption cannot have the system color")?;
        let known = new.known_face();
        let has_same_face = old.is_some_and(|o| o.face == new.face);
        let mut face = self.colors()[6];
        if !has_same_face {
            self.typeface.clear();
            face = match known {
                Some(face) => face,
                None => {
                    let name = encode_lmbcs(&new.face);
                    let size = u16::try_from(name.len()).map_err(|_| "the font is too long")?;
                    self.typeface = [&size.to_le_bytes()[..], &name].concat();
                    NAMED_FACE
                }
            };
        }
        let colors = self.colors();
        colors[6..10].copy_from_slice(&[face, new.attributes, color_number(color).0, new.size]);
        put(colors, 10, EXACT_COLOR);
        colors[12..15].copy_from_slice(&color);
        Ok(())
    }
}

/// The look of a caption, without what is usual.
fn look(caption: Option<&FrameCaption>) -> (Option<&FontStyle>, Option<[u8; 3]>) {
    let font = caption.and_then(|c| c.font.as_ref());
    let background = caption.and_then(|c| c.background);
    (
        font.filter(|f| f.to_string() != USUAL_FONT),
        background.filter(|b| *b != [0xFF; 3]),
    )
}

impl RawArea {
    fn apply_frame(
        &mut self,
        change: &AreaChange,
        border: Option<&[u8]>,
        compile: Compile<'_>,
    ) -> Outcome<()> {
        let FrameArea::Frame(new) = &change.new else {
            return Ok(());
        };
        let old = match &change.old {
            Some((_, FrameArea::Frame(old))) => Some(old),
            _ => None,
        };
        let given = |event: &str| change.formulas.iter().find(|f| f.0 == event);
        let compiled = |event: &str| -> Outcome<Option<Vec<u8>>> {
            let text = given(event).and_then(|f| f.1.as_ref());
            let formula = text.map(|t| compile(t).map_err(|e| format!("{event}: {e}")));
            formula.transpose()
        };
        let unknown = || "the frame is stored in an unknown way".to_owned();
        let mut parts = FrameParts::read(&self.body).ok_or_else(unknown)?;
        let body = &mut self.body;
        if old.map(|o| &o.name) != Some(&new.name) {
            parts.name = encode_lmbcs(&new.name);
        }
        if old.map(|o| &o.target) != Some(&new.target) {
            parts.target = encode_lmbcs(&new.target);
        }
        if old.map(|o| o.scroll_bars) != Some(new.scroll_bars) {
            set_flag(body, SCROLL_BARS, new.scroll_bars.is_some());
            let value = match new.scroll_bars {
                Some(true) => 1,
                Some(false) => 2,
                None => AUTOMATIC,
            };
            put(body, 8, value);
        }
        if old.map(|o| o.resizable) != Some(new.resizable) {
            body[7] = u8::from(!new.resizable);
        }
        if old.map(|o| o.border) != Some(new.border) {
            set_flag(body, NO_BORDER, !new.border);
            body[6] = u8::from(new.border);
        }
        let margins = [
            (
                MARGIN_WIDTH,
                10,
                old.map(|o| o.margin_width),
                new.margin_width,
            ),
            (
                MARGIN_HEIGHT,
                12,
                old.map(|o| o.margin_height),
                new.margin_height,
            ),
        ];
        for (flag, at, old, new) in margins {
            if old != Some(new) {
                set_flag(body, flag, new.is_some());
                put(body, at, new.unwrap_or(1));
            }
        }
        set_flag(body, INITIAL_FOCUS, new.initial_focus);
        // Each frame also has the color of the borders around it.
        if let Some(color) = border {
            body[26..29].copy_from_slice(color);
        }

        let old_caption = old.and_then(|o| o.caption.as_ref());
        let formula = compiled(CAPTION)?;
        if given(CAPTION).is_some() {
            match &mut parts.caption {
                Some((stored, _)) => *stored = formula.unwrap_or_default(),
                None => parts.caption = Some((formula.unwrap_or_default(), [0; 6])),
            }
        }
        let place = |c: &FrameCaption| (c.has_text, c.has_arrows, c.side, c.centered, c.open);
        if old_caption.map(place) != new.caption.as_ref().map(place) {
            let caption = new.caption.as_ref();
            set_flag(body, CAPTION_TEXT, caption.is_some_and(|c| c.has_text));
            set_flag(body, CAPTION_ARROWS, caption.is_some_and(|c| c.has_arrows));
            if let Some(caption) = caption {
                let (open, is_percent) = match caption.open {
                    Some(FrameSize::Percent(n)) => (n, true),
                    Some(FrameSize::Pixels(n) | FrameSize::Relative(n)) => (n, false),
                    None => (0, false),
                };
                if old_caption.map(|c| c.open) != Some(caption.open) {
                    set_flag(body, CAPTION_PERCENT, is_percent);
                }
                let side = SIDES.iter().position(|s| *s == caption.side).unwrap_or(0);
                let place = &mut parts.caption.get_or_insert((Vec::new(), [0; 6])).1;
                put(place, 0, side as u16);
                if old_caption.map(|c| c.centered) != Some(caption.centered) {
                    put(place, 2, if caption.centered { 2 } else { 0 });
                }
                put(place, 4, open);
            }
        }
        let is_empty = |c: &(Vec<u8>, [u8; 6])| c.0.is_empty();
        if new.caption.is_none()
            && old_caption.is_some()
            && parts.caption.as_ref().is_some_and(is_empty)
        {
            set_flag(body, CAPTION_PERCENT, false);
            parts.caption = None;
        }
        let ((old_font, old_background), (font, background)) =
            (look(old_caption), look(new.caption.as_ref()));
        // What an invisible one had does not count.
        let is_new = old_caption.is_none();
        if new.caption.is_some() && (is_new || old_font != font) {
            let usual = FontStyle::parse(USUAL_FONT)?;
            let old_font = old_caption.and_then(|c| c.font.as_ref());
            parts.set_font(old_font, font.unwrap_or(&usual))?;
        }
        if new.caption.is_some() && (is_new || old_background != background) {
            let colors = parts.colors();
            put(colors, 0, EXACT_COLOR);
            colors[2..5].copy_from_slice(&background.unwrap_or([0xFF; 3]));
        }
        parts.write(body)?;

        self.set_contents(old, new, [NAME, ELEMENT_KIND].map(given), &compiled)
    }

    /// What the frame shows, in the record behind it.
    fn set_contents(
        &mut self,
        old: Option<&Frame>,
        new: &Frame,
        given: [Option<&(&'static str, Option<String>)>; 2],
        compiled: &dyn Fn(&str) -> Outcome<Option<Vec<u8>>>,
    ) -> Outcome<()> {
        let at = self.behind.iter().position(|r| r.0 == LINK);
        let is_same = old.map(|o| &o.contents) == Some(&new.contents);
        let has_formula = given.iter().any(Option::is_some);
        let has_choices = old.map(choices) == Some(choices(new));
        if is_same && !has_formula && has_choices {
            return Ok(());
        }
        let stored = at.map(|at| stored_formulas(&self.behind[at].1));
        let stored = stored.unwrap_or_default();
        let mut both = Vec::new();
        for ((event, stored), given) in [NAME, ELEMENT_KIND].into_iter().zip(stored).zip(given) {
            both.extend(match given {
                Some(_) => compiled(event)?.unwrap_or_default(),
                None => stored,
            });
        }
        let mut body = match (&new.contents, at) {
            (None, _) => None,
            (Some(_), Some(at)) if is_same && !has_formula => Some(self.behind[at].1.clone()),
            // Only the formula is another one.
            (Some(_), Some(at)) if is_link_with_other_name(old, new) => {
                let body = replace_formulas(&self.behind[at].1, &both);
                Some(body.ok_or("the formula is stored in an unknown way")?)
            }
            (Some(link), _) => Some(encode_link(link, &both)?),
        };
        if let Some(body) = &mut body {
            set_choices(body, choices(new));
        }
        match (body, at) {
            (Some(body), Some(at)) => self.behind[at].1 = body,
            (Some(body), None) => self.behind.insert(0, (LINK, body)),
            (None, Some(at)) => {
                self.behind.remove(at);
            }
            (None, None) => {}
        }
        Ok(())
    }
}

/// Is only the formula for the name another one?
fn is_link_with_other_name(old: Option<&Frame>, new: &Frame) -> bool {
    let old = old.and_then(|o| o.contents.as_ref());
    match (old, &new.contents) {
        (Some(old), Some(new)) => {
            let same = old.kind == new.kind && old.database == new.database;
            old.is_formula && new.is_formula && same
        }
        _ => false,
    }
}

/// Give framesets other frames, as [`design_text_changes`](crate::design_text_changes) finds
/// them in an edited text.
///
/// Returns an error, and never a partial result, if a frameset cannot be changed.
pub fn change_framesets(
    db: &Database,
    framesets: &[(u32, FrameChanges)],
    locale: &Locale,
    changed: Timedate,
) -> Result<Vec<u8>> {
    check_version(db, "frameset")?;
    let mut changed = next_time(db, changed)?;
    let mut image = Image::new(db, Some(changed))?;
    for (n, (id, changes)) in framesets.iter().enumerate() {
        if n > 0 {
            changed = image.tick().unwrap_or(changed);
        }
        let note = find_note(db, *id, "frameset")?;
        let source = db.design_source(&note);
        let title = source.map(|s| s.title).unwrap_or_default();
        let mut record = Record::read(db, &note, &title)?;
        let places = record.positions(FRAMES);
        let items = db.note_items(&note);
        let old: Vec<Vec<u8>> = places.iter().map(|at| items[*at].data().to_vec()).collect();
        let compile = |text: &str| compile_text(text, locale, changed);
        let new = changes.rich_text(&old, &compile);
        let new = new.map_err(|detail| refuse(&title, detail))?;
        record.count_version(changed);
        if new != old.concat() {
            replace_items(&mut record, &places, &title, rich_text(&title, &new, &[])?)?;
        }
        if let Some(formula) = changes.title() {
            let item = formula.map(|f| title_item(f, &compile)).transpose();
            let item = item.map_err(|detail| refuse(&title, detail))?;
            let sequence = record.sequence_number();
            record.take_items(&[WINDOW_TITLE, "$WINDOWTITLE"]);
            let items: Vec<OwnItem<'_>> = item.into_iter().collect();
            add_own_items(&mut image, &mut record, &items, sequence)?;
        }
        record.take_items(&["$Signature"]);
        store_in(&mut image, &note, record)?;
        design_changed(&mut image, changed)?;
    }
    image.finish()
}

/// The item with the title of the window.
pub(crate) fn title_item(formula: &str, compile: Compile<'_>) -> Outcome<OwnItem<'static>> {
    let formula = compile(formula).map_err(|e| format!("window title: {e}"))?;
    Ok((WINDOW_TITLE, TYPE_FORMULA, TITLE_FLAGS, formula))
}

#[cfg(test)]
mod tests {
    use nsf_core::Error;

    use super::*;
    use crate::{create_database, create_design, replace_element_file, NewDesign, NewKind};

    const TIME: Timedate = Timedate {
        inner_0: 6_000_000,
        inner_1: 2_470_000,
    };
    const TEXT: &str = "\
title: Main
alias: M
comment: All of it

---- frames ----
columns 200px 2* *, spacing 2px, border 3px, border color dark blue
    frame Left, page \"Menu\", links open in \"Right, below\", no scroll bars, fixed size
    rows 30% *
        frame Top, view \"All\\Docs\" in the mail file, gets the focus, no action bar, \
simple appearance, scroll bars, 3D border, margin width 0px, margin height 9px
        frame \"Right, below\", form from a formula, caption and arrows centered at the top, \
opens to 40px, caption font (Verdana 8, bold, #010203), caption background yellow
    frame, element from a formula, arrows at the left, opens to 30%

---- frame Right, below, caption (formula) ----
\"Text\"

---- frame Right, below, name of the element (formula) ----
\"A\" + \"B\"

---- frame, name of the element (formula) ----
@Subset(\"C\"; 1)

---- frame, kind of the element (formula) ----
\"Page\"

---- window title (formula) ----
@DbTitle
";

    /// The text of the element in the database, which is the only one.
    fn text_of(raw: &[u8]) -> (u32, String) {
        let db = Database::open(raw).unwrap();
        let notes = db.enumerate_notes().unwrap().notes;
        let texts = notes.iter().filter_map(|n| {
            let source = db.design_source(n)?;
            assert_eq!(source.problems, [""; 0]);
            Some((n.rrv_identifier, source.text(None)))
        });
        let mut texts: Vec<_> = texts.collect();
        assert_eq!(texts.len(), 1);
        texts.remove(0)
    }

    fn create(text: &str) -> Result<Vec<u8>> {
        let empty = create_database("Test", TIME).unwrap();
        let new = NewDesign {
            kind: NewKind::Frameset,
            title: "New",
            contents: text.as_bytes(),
        };
        let db = Database::open(&empty).unwrap();
        create_design(&db, &[new], &Locale::us(), TIME).map(|r| r.0)
    }

    fn change(raw: &[u8], text: &str) -> Result<Option<Vec<u8>>> {
        let db = Database::open(raw).unwrap();
        let (id, _) = text_of(raw);
        let changed = replace_element_file(&db, id, 0, text.as_bytes(), &Locale::us(), TIME);
        changed.map(|c| c.bytes)
    }

    fn message(error: Error) -> String {
        error.to_string()
    }

    #[test]
    fn new_framesets_have_what_the_text_says() {
        let raw = create(TEXT).unwrap();
        // Formulas are in the order of the frames, and the name is in front of the kind.
        let (_, text) = text_of(&raw);
        let lines = |text: &str| {
            let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
            lines.sort();
            lines
        };
        assert_eq!(lines(&text), lines(TEXT));
        assert_eq!(text_of(&create(&text).unwrap()).1, text);
        assert!(change(&raw, &text).unwrap().is_none());
    }

    #[test]
    fn everything_can_be_changed_and_changed_back() {
        let raw = create(TEXT).unwrap();
        let (_, old) = text_of(&raw);
        let edits: [&[(&str, &str)]; 9] = [
            &[("no scroll bars, fixed size", "scroll bars, 3D border")],
            &[(", spacing 2px, border 3px, border color dark blue", "")],
            &[("no action bar, simple", "no header, simple")],
            &[(" in the mail file", " in database 85255F6B:005A8AFA")],
            &[
                (", arrows at the left, opens to 30%", ""),
                ("columns 200px 2* *", "columns 5% 9* 10px"),
            ],
            &[(", caption font (Verdana 8, bold, #010203)", "")],
            // The name of a frame, with its headings or without them.
            &[("Right, below", "Other")],
            &[("@DbTitle", "@DbName")],
            &[("\"A\" + \"B\"", "\"A\" + \"C\"")],
        ];
        for edits in edits {
            let mut new = old.clone();
            for (from, to) in edits {
                assert!(new.contains(from), "{from}");
                new = new.replace(from, to);
            }
            let changed = change(&raw, &new).unwrap().unwrap();
            // A name without a comma has no quotation marks.
            let new = new.replace("\"Other\"", "Other");
            assert_eq!(text_of(&changed).1, new);
            let back = change(&changed, &old).unwrap().unwrap();
            assert_eq!(text_of(&back).1, old);
        }

        // The headings can still have the old name, or the one in quotation marks.
        let new = old.replace("frame \"Right, below\"", "frame Other");
        assert_eq!(new.matches("frame Other").count(), 1);
        let changed = change(&raw, &new).unwrap().unwrap();
        let expected = new.replace("frame Right, below", "frame Other");
        assert_eq!(text_of(&changed).1, expected);
        let new = old.replace("---- frame Right, below,", "---- frame \"Right, below\",");
        assert!(change(&raw, &new).unwrap().is_none());
    }

    #[test]
    fn frames_are_added_moved_and_removed() {
        let raw = create(TEXT).unwrap();
        let (_, old) = text_of(&raw);
        let left = old.lines().find(|l| l.contains("frame Left")).unwrap();
        let without = old.replace(&format!("{left}\n"), "");
        let moved = without.replace("columns 200px 2* *", "columns 2* *");
        let with_left = format!("    rows 30% *\n    {left}");
        let moved = moved.replace("    rows 30% *", &with_left);
        let moved = moved.replace("rows 30% *", "rows 5px 30% *");
        let changed = change(&raw, &moved).unwrap().unwrap();
        assert_eq!(text_of(&changed).1, moved);

        // Without its title, and with a frame that has nothing.
        let new =
            "title: Main\nalias: M\ncomment: All of it\n\n---- frames ----\ncolumns *\n    frame\n";
        let changed = change(&raw, new).unwrap().unwrap();
        assert_eq!(text_of(&changed).1, new);
        let back = change(&changed, &old).unwrap().unwrap();
        assert_eq!(text_of(&back).1, old);
    }

    #[test]
    fn captions_are_at_borders_that_designer_keeps() {
        let text = |sets: &str| format!("title: A\n\n---- frames ----\n{sets}\n");
        let possible = [
            "rows * *\n    frame A, caption at the bottom\n    frame B, caption at the top",
            "rows * *\n    frame A, arrows at the bottom, fixed size\n    columns * *\n        \
             frame B, arrows at the right\n        frame C, arrows at the left",
        ];
        for sets in possible {
            create(&text(sets)).unwrap();
        }
        let refused = [
            "rows * *\n    frame A, caption at the top\n    frame B",
            "rows * *\n    frame A\n    frame B, arrows at the left",
            "columns * *\n    frame A\n    frame B, caption at the left",
            // The border to the frame above belongs to the rows, not to this frame.
            "rows * *\n    frame A\n    columns * *\n        frame B, caption at the top\n        \
             frame C",
        ];
        for sets in refused {
            assert!(
                message(create(&text(sets)).unwrap_err()).contains("frame"),
                "{sets}"
            );
        }
    }

    #[test]
    fn frames_open_documents_by_their_ids() {
        let id = "FEDCBA9876543210FEDCBA9876543210";
        let view = "0123456789ABCDEF0123456789ABCDEF";
        let links = [
            format!("document \"{id}\""),
            format!("document \"{id}\" in view \"{view}\""),
            format!("document \"{id}\" in view \"{view}\" in database 85255F6B:005A8AFA"),
        ];
        let text = |link: &str| {
            format!(
                "title: New\n\n---- frames ----\ncolumns * *\n    frame A, {link}\n    frame B\n"
            )
        };
        let mut raw = create(&text("page \"Menu\"")).unwrap();
        // Notes looks for the IDs in the wrong database if the link does not name one.
        let own = Database::open(&raw).unwrap().replica_id().unwrap();
        for link in &links {
            let found = match link.contains("in database") {
                true => text(link),
                false => text(&format!("{link} in database {own}")),
            };
            raw = change(&raw, &text(link)).unwrap().unwrap();
            assert_eq!(text_of(&raw).1, found);
            let made = text_of(&create(&text(link)).unwrap()).1;
            assert!(
                made.contains(link) && made.contains("in database"),
                "{made}"
            );
        }
    }

    #[test]
    fn mistakes_are_refused_with_their_lines() {
        let raw = create(TEXT).unwrap();
        let (_, old) = text_of(&raw);
        let cases = [
            (
                "columns 200px 2* *",
                "columns 200px 2*",
                "line 11: the set of frames in line 6 has fewer",
            ),
            (
                "columns 200px 2* *",
                "columns 200px 2* * *",
                "line 6: 1 frame(s) are missing",
            ),
            (
                "columns 200px 2* *",
                "columns 200px 2x *",
                "line 6: '2x' is no size",
            ),
            (
                "columns 200px 2* *",
                "columns 200px 101% *",
                "line 6: '101%' is no size",
            ),
            (
                "rows 30% *",
                "rows 30% *, columns * *",
                "Notes only divides an area",
            ),
            ("        frame Top", "    frame Top", "with 4 more spaces"),
            (
                "        frame Top",
                "       frame Top",
                "each level has 4 spaces",
            ),
            (
                "gets the focus",
                "gets focus",
                "'gets focus' is not understood",
            ),
            ("gets the focus", "3D border", "'3D border' does not fit"),
            ("page \"Menu\"", "page Menu", "a name is in quotation marks"),
            (
                "page \"Menu\"",
                "page \"Menu",
                "a quotation mark is missing",
            ),
            (
                "page \"Menu\"",
                "document \"Menu\"",
                "a document is given by its universal ID",
            ),
            (
                "page \"Menu\"",
                "image \"Menu\"",
                "a frame cannot show this",
            ),
            ("page \"Menu\"", "page from a formula", "is missing"),
            (
                "form from a formula",
                "form \"F\"",
                "needs a kind in the line",
            ),
            (", element from a formula", "", "needs a kind in the line"),
            ("caption and arrows centered", "arrows", "opens to"),
            (
                "caption and arrows centered at the top",
                "caption at the bottom",
                "line 10: a caption with a text needs a frame above or below it in the same \
                 'rows', here at the top",
            ),
            (
                "arrows at the left",
                "arrows at the right",
                "line 11: arrows need the border to another frame of the same 'rows' or \
                 'columns', here at the left",
            ),
            (
                "arrows at the left",
                "caption at the left",
                "so this frame can have none",
            ),
            ("frame, kind of", "frame Top, kind of", "needs the formula"),
            ("frame, kind of", "frame X, kind of", "belongs to no frame"),
            ("@DbTitle", "", "the code is missing"),
            ("@DbTitle", "@DbTitle +", "window title"),
            (
                "---- window title (formula)",
                "---- hide when (formula)",
                "is none that a frameset",
            ),
            ("title: Main", "title: A|B", "is no name"),
        ];
        for (from, to, expected) in cases {
            assert!(old.contains(from), "{from}");
            let new = old.replacen(from, to, 1);
            match change(&raw, &new) {
                Err(error) => {
                    let text = message(error);
                    assert!(text.contains(expected), "{to}: {text}");
                }
                // The formula stays with what is no longer shown.
                Ok(_) => assert_eq!(expected, "opens to", "{to}"),
            }
        }
        let new = |text: &str| message(create(text).unwrap_err());
        assert!(new("title: A").contains("has no lines"));
        assert!(new("title: A\nselection: B").contains("is not understood"));
        let twice = TEXT.replace(
            "---- frame Right, below, name of",
            "---- frame Right, below, caption",
        );
        let twice = twice.replace("caption of", "caption");
        assert!(create(&twice).is_err());
    }

    #[test]
    fn what_the_text_does_not_show_stays() {
        let raw = create(TEXT).unwrap();
        let db = Database::open(&raw).unwrap();
        let (id, old) = text_of(&raw);
        let note = find_note(&db, id, "").unwrap();
        let names = db.bucket_descriptor_block().unwrap().unwrap();
        let data = |db: &Database, note| -> Vec<u8> {
            let items = db.note_items(note);
            let item = items.iter().find(|i| names.name(i.name_id) == Some(FRAMES));
            item.unwrap().data().to_vec()
        };
        let mut stored = data(&db, &note);
        // An unknown flag in the first frame, and attributes for HTML behind it.
        let walk = walk_cd(&stored);
        let frame = walk
            .records
            .iter()
            .position(|r| r.signature == FRAME)
            .unwrap();
        let start = |n: usize| walk.records[n].bytes.as_ptr() as usize - stored.as_ptr() as usize;
        let (flags, behind) = (start(frame) + 4, start(frame + 2));
        let attributes = [0x7A, 0xFF, 8, 0, 1, 2, 3, 4];
        stored.splice(behind..behind, attributes);
        stored[flags] |= 8;
        let edited = old.replace("frame Left, page \"Menu\"", "frame Left, page \"New\"");
        let source = db.design_source(&note).unwrap();
        let changes = take_frames(&source, &edited).unwrap().unwrap();
        let compile = |text: &str| compile_text(text, &Locale::us(), TIME);
        let new = changes.rich_text(&[stored.clone()], &compile).unwrap();
        assert_eq!(new[flags], stored[flags]);
        let at = new.windows(8).position(|w| w == attributes).unwrap();
        // The new name is one byte shorter, and there was none to fill it up.
        assert_eq!(at, behind);
        assert_eq!(new[at..], stored[behind..]);
    }
}
