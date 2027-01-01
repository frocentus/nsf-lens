//! Design elements as text, as `nsf-lens design` writes them to files.

use crate::agents::AgentOptions;
use crate::database_properties::DatabaseProperties;
use crate::design::{CodeLanguage, DesignCode, DesignKind, DesignSource, HEADER_END};
use crate::embedded::DesignEmbedded;
use crate::frames::{ElementLink, Frame, FrameArea, FrameSet, FrameSize};
use crate::hotspots::DesignHotspot;
use crate::outline::{OutlineContents, OutlineEntry};
use crate::pictures::DesignImage;
use crate::sections::DesignSection;
use crate::text_styles::{color_text, hide_formulas};
use crate::view::{ColumnAlignment, ViewColumn, ViewDesign, ViewTotal};
use crate::view_options::with_formula;
use crate::{
    Calendar, ColumnLook, FontStyle, Formula, Locale, Result, TextStyle, ViewOptions,
    DEFAULT_STYLE, TITLE_STYLE,
};

/// The font of the caption of a new frame.
const USUAL_CAPTION_FONT: &str = "sans-serif 10";

impl DesignSource {
    /// Everything in the element that is text, in sections. Views and folders
    /// need their [`ViewDesign`] for the selection and the columns. Formulas are
    /// written with the regional settings of the USA.
    pub fn text(&self, view: Option<&ViewDesign>) -> String {
        let options = view.and_then(|v| v.options.as_ref());
        let options = options.map(ViewOptions::text);
        let styles = view.map(|v| &v.styles).filter(|s| !s.is_empty());
        let styles = styles.unwrap_or(&self.styles);
        text(
            self,
            options.as_deref(),
            view.and_then(calendar_text).as_deref(),
            styles,
            view.map(view_text).as_deref(),
        )
    }
}

impl ViewDesign {
    /// The selection and, for each column, its properties and formula.
    pub fn text(&self) -> String {
        view_text(self)
    }
}

fn printable(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { '\u{FFFD}' } else { c })
        .collect()
}

fn source_text(formula: &Result<Formula>, selects: bool) -> String {
    let text = match formula {
        Ok(formula) if selects => formula.selection_source(&Locale::us()),
        Ok(formula) => formula.source(&Locale::us()),
        Err(e) => format!("NOT READ: {e}"),
    };
    // Tabs are common in formulas and harmless.
    let line = |line: &str| {
        line.split('\t')
            .map(printable)
            .collect::<Vec<_>>()
            .join("\t")
    };
    let lines = text.lines().map(|text| format!("    {}", line(text)));
    lines.collect::<Vec<_>>().join("\n")
}

fn total_label(total: ViewTotal) -> &'static str {
    match total {
        ViewTotal::Sum => "sum",
        ViewTotal::AveragePerChild => "average per child",
        ViewTotal::PercentOfAll => "percent of all",
        ViewTotal::PercentOfParent => "percent of parent",
        ViewTotal::AveragePerDocument => "average per document",
    }
}

fn calendar_text(design: &ViewDesign) -> Option<String> {
    let mut out = design.calendar.as_ref()?.text();
    for (line, font) in Calendar::FONTS.iter().zip(&design.calendar_fonts) {
        let name = design.styles.get(*font).map(|s| &s.name[..]);
        if let Some(name) = name.filter(|name| *name != DEFAULT_STYLE) {
            out += &format!("{line}: {name}\n");
        }
    }
    Some(out)
}

fn view_text(design: &ViewDesign) -> String {
    let mut out = String::new();
    if let Some(selection) = &design.selection {
        out += &format!("selection:\n{}\n", source_text(selection, true));
    }
    for (i, column) in design.columns.iter().enumerate() {
        out += &format!(
            "column {}: {}\n",
            i + 1,
            heading_of_column(column, &design.columns)
        );
        if let Some(formula) = column.formula() {
            out += &format!("{}\n", source_text(&formula, false));
        } else if let Some(constant) = &column.constant {
            out += &format!("    constant: {}\n", printable(&constant.text()));
        }
        let font = |at: Option<usize>| Some(&design.styles.get(at?)?.name[..]);
        let fonts = design.fonts.get(i);
        let fonts = [
            ("font", font(fonts.map(|f| f.0)), DEFAULT_STYLE),
            ("title font", font(fonts.map(|f| f.1)), TITLE_STYLE),
        ];
        for (line, name, usual) in fonts {
            if let Some(name) = name.filter(|name| *name != usual) {
                out += &format!("  {line}: {name}\n");
            }
        }
        if let Some(numbers) = column.look.numbers_text() {
            out += &format!("  numbers: {}\n", printable(&numbers));
        }
        if let Some(dates) = column.look.dates_text() {
            out += &format!("  dates: {}\n", printable(&dates));
        }
        if let Some(names) = column.look.names_text() {
            out += &format!("  names: {}\n", printable(&names));
        }
        if let Some(image) = column.look.twistie_image() {
            out += &with_formula("  twistie image", &image);
        }
        if let Some(view) = &column.opens {
            out += &format!("  click opens: {}\n", printable(view));
        }
        if let Some(formula) = column.hide_formula() {
            out += &format!("  hidden when:\n{}\n", source_text(&formula, false));
        }
    }
    out
}

/// Name, title and properties of a column.
fn heading_of_column(column: &ViewColumn, all: &[ViewColumn]) -> String {
    let mut line = printable(&column.name);
    if !column.title.trim().is_empty() {
        line += &format!(" \"{}\"", printable(column.title.trim()));
    }
    let width = format!("width {}", f64::from(column.width) / 8.0);
    let mut properties = vec![&width[..]];
    if let Some(sort) = column.sort {
        properties.push(match sort.descending {
            true => "descending",
            false => "ascending",
        });
        if sort.category {
            properties.push("category");
        }
    }
    let sorts = column.sort.is_some() || column.click_ascending || column.click_descending;
    let mut add = |is_set: bool, name| {
        if is_set {
            properties.push(name);
        }
    };
    add(column.click_ascending, "click ascending");
    add(column.click_descending, "click descending");
    let second = column
        .second
        .filter(|_| column.click_ascending || column.click_descending);
    let second = second.and_then(|(i, down)| Some((printable(&all.get(i)?.name), down)));
    let second = second.filter(|(name, _)| !name.is_empty() && !name.contains(", "));
    let second = second.map(|(name, down)| {
        let order = if down { "descending" } else { "ascending" };
        format!("then by {name} {order}")
    });
    properties.extend(second.as_deref());
    let mut add = |is_set: bool, name| {
        if is_set {
            properties.push(name);
        }
    };
    add(column.hidden, "hidden");
    add(column.responses_only, "responses only");
    add(column.separate_values, "separate values");
    add(column.alignment == ColumnAlignment::Right, "right");
    add(column.alignment == ColumnAlignment::Center, "centered");
    properties.extend(column.total.map(total_label));
    for word in column.look.words() {
        if sorts || !ColumnLook::is_about_sorting(word) {
            properties.push(word);
        }
    }
    let shared = column.shared.as_ref().map(|s| printable(&s.to_string()));
    properties.extend(shared.as_deref());
    format!("{line} ({})", properties.join(", "))
}

impl FrameSet {
    /// One line for each area, below the one it belongs to.
    pub fn text(&self) -> String {
        let mut out = String::new();
        frameset_text(self, 0, &mut out);
        out
    }
}

fn frameset_text(set: &FrameSet, depth: usize, out: &mut String) {
    let list = |sizes: &[FrameSize]| {
        let sizes = sizes.iter().map(size_text);
        sizes.collect::<Vec<_>>().join(" ")
    };
    let mut parts = Vec::new();
    if set.rows.len() > 1 {
        parts.push(format!("rows {}", list(&set.rows)));
    }
    if set.columns.len() > 1 || set.rows.len() == 1 {
        parts.push(format!("columns {}", list(&set.columns)));
    }
    if set.spacing > 0 {
        parts.push(format!("spacing {}px", set.spacing));
    }
    parts.extend(set.border_width.map(|width| format!("border {width}px")));
    if set.border_color.is_some() {
        parts.push(format!("border color {}", color_text(set.border_color)));
    }
    *out += &format!("{}{}\n", "    ".repeat(depth), parts.join(", "));
    for area in &set.areas {
        match area {
            FrameArea::Set(set) => frameset_text(set, depth + 1, out),
            FrameArea::Frame(frame) => {
                *out += &format!("{}{}\n", "    ".repeat(depth + 1), frame_text(frame));
            }
        }
    }
}

/// As in HTML, `*` is what the others leave.
fn size_text(size: &FrameSize) -> String {
    match size {
        FrameSize::Pixels(value) => format!("{value}px"),
        FrameSize::Percent(value) => format!("{value}%"),
        FrameSize::Relative(1) => "*".into(),
        FrameSize::Relative(value) => format!("{value}*"),
    }
}

/// A text in quotation marks. Those inside of it are there twice.
fn quoted(text: &str) -> String {
    format!("\"{}\"", printable(text).replace('"', "\"\""))
}

/// The name of a frame, only in quotation marks if they are needed.
fn frame_name(name: &str) -> String {
    let is_plain = !name.contains([',', '"', '(', ')']) && name.trim() == name && !name.is_empty();
    match is_plain {
        true => printable(name),
        false => quoted(name),
    }
}

fn frame_text(frame: &Frame) -> String {
    let mut parts = vec![match frame.name.as_str() {
        "" => "frame".to_owned(),
        name => format!("frame {}", frame_name(name)),
    }];
    parts.extend(frame.contents.as_ref().map(link_text));
    if !frame.target.is_empty() {
        parts.push(format!("links open in {}", frame_name(&frame.target)));
    }
    let mut add = |is_set: bool, text: &str| {
        if is_set {
            parts.push(text.to_owned());
        }
    };
    add(frame.initial_focus, "gets the focus");
    add(frame.hides_action_bar, "no action bar");
    add(frame.hides_header, "no header");
    add(frame.simple_appearance, "simple appearance");
    add(frame.scroll_bars == Some(true), "scroll bars");
    add(frame.scroll_bars == Some(false), "no scroll bars");
    add(!frame.resizable, "fixed size");
    add(frame.border, "3D border");
    if let Some(width) = frame.margin_width {
        add(true, &format!("margin width {width}px"));
    }
    if let Some(height) = frame.margin_height {
        add(true, &format!("margin height {height}px"));
    }
    if let Some(caption) = &frame.caption {
        let shown = match (caption.has_text, caption.has_arrows) {
            (true, true) => "caption and arrows",
            (true, false) => "caption",
            (false, _) => "arrows",
        };
        let centered = if caption.centered { " centered" } else { "" };
        add(true, &format!("{shown}{centered} at the {}", caption.side));
        if let Some(size) = &caption.open {
            add(true, &format!("opens to {}", size_text(size)));
        }
        let font = caption.font.as_ref().map(FontStyle::to_string);
        if let Some(font) = font.filter(|f| f != USUAL_CAPTION_FONT) {
            add(true, &format!("caption font ({font})"));
        }
        if let Some(color) = caption.background.filter(|c| *c != [0xFF; 3]) {
            let color = color_text(Some(color));
            add(true, &format!("caption background {color}"));
        }
    }
    parts.join(", ")
}

/// An entry of an outline in a line, further to the right for each level.
fn entry_text(number: usize, entry: &OutlineEntry) -> String {
    let mut parts = vec![match entry.label.as_str() {
        "" => format!("entry {number}"),
        label => format!("entry {number} {}", quoted(label)),
    }];
    if !entry.alias.is_empty() {
        parts.push(format!("alias {}", quoted(&entry.alias)));
    }
    if !entry.popup.is_empty() {
        parts.push(format!("popup {}", quoted(&entry.popup)));
    }
    parts.push(match &entry.contents {
        OutlineContents::None => "no contents".into(),
        OutlineContents::Action => "action".into(),
        OutlineContents::Link(link) => link_text(link),
        OutlineContents::OtherViews => "all other views".into(),
        OutlineContents::OtherFolders => "all other folders".into(),
        OutlineContents::OtherPrivateViews => "all other private views".into(),
        OutlineContents::OtherPrivateFolders => "all other private folders".into(),
        OutlineContents::Special(kind) => format!("special kind {kind}"),
    });
    if !entry.target.is_empty() {
        parts.push(format!("opens in {}", frame_name(&entry.target)));
    }
    parts.extend(entry.image.as_ref().map(link_text));
    let mut add = |is_set: bool, text: &str| {
        if is_set {
            parts.push(text.to_owned());
        }
    };
    add(!entry.shows_image, "without image");
    add(entry.keeps_focus, "keeps the focus");
    add(entry.hidden_in_notes, "hidden in Notes");
    add(entry.hidden_on_web, "hidden on the web");
    add(entry.right_to_left, "right to left");
    let indent = "    ".repeat(entry.level.min(32).into());
    format!("{indent}{}", parts.join(", "))
}

/// Such as `form "Memo" in the mail file`.
pub(crate) fn link_text(link: &ElementLink) -> String {
    let mut text = match (link.is_formula, link.name.as_str()) {
        (true, _) => format!("{} from a formula", link.kind),
        (false, "") => link.kind.to_owned(),
        (false, name) => format!("{} {}", link.kind, quoted(name)),
    };
    if let Some(view) = &link.view {
        text += &format!(" in view {}", quoted(view));
    }
    if let Some(database) = &link.database {
        let is_id = database.contains(':');
        let the = if is_id { "database" } else { "the" };
        text += &match (link.kind, is_id) {
            ("database", true) => format!(" {database}"),
            _ => format!(" in {the} {database}"),
        };
    }
    text
}

impl DesignCode {
    /// Its place, event and language, as in the text of the element.
    pub fn heading(&self) -> String {
        heading(self)
    }
}

fn heading(code: &DesignCode) -> String {
    let language = match code.language {
        CodeLanguage::Formula => "formula",
        CodeLanguage::LotusScript => "LotusScript",
        CodeLanguage::JavaScript => "JavaScript",
        CodeLanguage::ServerJavaScript => "server JavaScript",
        CodeLanguage::SimpleAction => "simple actions",
    };
    let place = [code.place.as_str(), code.event.as_str()];
    let place = place.into_iter().map(one_line);
    let place: Vec<String> = place.filter(|p| !p.is_empty()).collect();
    match place.as_slice() {
        [] => language.to_owned(),
        place => format!("{} ({language})", place.join(", ")),
    }
}

/// The images that have other properties than the usual ones.
fn image_lines(images: &[DesignImage]) -> String {
    let mut out = String::new();
    for image in images {
        let (words, lines) = (image.look.words(), image.lines());
        if words.is_empty() && lines.is_empty() {
            continue;
        }
        let separator = if words.is_empty() { "" } else { " " };
        out += &format!("{}:{separator}{words}\n", image.name);
        for (key, value) in lines {
            out += &format!("    {key}: {}\n", one_line(&value));
        }
    }
    out
}

/// The views and outlines in the text, always with their size.
fn embedded_lines(elements: &[DesignEmbedded]) -> String {
    let mut out = String::new();
    for element in elements {
        out += &format!("{}: {}\n", element.listed(), element.look.words());
        for (key, value) in element.lines() {
            out += &format!("    {key}: {}\n", one_line(&value));
        }
    }
    out
}

/// The action hotspots, pop-ups and links in the text, always with their kind.
fn hotspot_lines(hotspots: &[DesignHotspot]) -> String {
    let mut out = String::new();
    for hotspot in hotspots {
        out += &format!("{}: {}\n", hotspot.name, hotspot.look.words());
        for (key, value) in hotspot.lines() {
            out += &format!("    {key}: {}\n", one_line(&value));
        }
    }
    out
}

pub(crate) fn one_line(text: &str) -> String {
    let is_space = |c: char| c.is_whitespace() || c == '\0';
    text.split(is_space)
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The sections in the text that the user can expand and collapse.
fn section_lines(sections: &[DesignSection]) -> String {
    let mut out = String::new();
    for section in sections {
        out += &format!("{}: {}\n", section.name, section.look.words());
        for (key, value) in section.lines() {
            out += &format!("    {key}: {value}\n");
        }
    }
    out
}

/// Everything that is text in an element, in sections.
fn text(
    element: &DesignSource,
    options: Option<&str>,
    calendar: Option<&str>,
    styles: &[TextStyle],
    columns: Option<&str>,
) -> String {
    if let Some(properties) = &element.database {
        let heading = DatabaseProperties::HEADING;
        let sections = properties.sections().into_iter();
        let sections = sections.map(|(name, text)| format!("\n---- {name} ----\n{text}"));
        let sections: String = sections.collect();
        return format!("---- {heading} ----\n{}{sections}", properties.text());
    }
    let mut out = element.head().text(element.kind);
    let mut section = |heading: &str, text: &str| {
        out += &format!("\n---- {heading} ----\n{}\n", text.trim_end());
    };
    if let Some(options) = options {
        section("view", options);
    }
    if let Some(calendar) = calendar {
        section("calendar", calendar);
    }
    if let Some(options) = &element.options {
        section(options.heading(), &options.text());
    }
    if let Some(agent) = &element.agent {
        section(AgentOptions::HEADING, &agent.text());
        for (heading, text) in [
            (AgentOptions::SEARCH_HEADING, agent.search_text()),
            (AgentOptions::ACTIONS_HEADING, agent.actions_text()),
        ] {
            if !text.is_empty() {
                section(heading, &text);
            }
        }
        // The code is a file of its own.
        return out;
    }
    let styles = styles.iter().map(|s| s.to_string());
    let styles = styles.collect::<Vec<_>>().join("\n");
    if let Some(columns) = columns {
        if !styles.is_empty() {
            section("styles", &styles);
        }
        section("columns", columns);
    }
    if let Some(frames) = &element.frames {
        section("frames", &frames.text());
    }
    if !element.entries.is_empty() {
        let lines = element.entries.iter().enumerate();
        let lines = lines.map(|(i, entry)| entry_text(i + 1, entry));
        section("entries", &lines.collect::<Vec<_>>().join("\n"));
    }
    if !styles.is_empty() && columns.is_none() {
        section("styles", &styles);
    }
    if !element.text.is_empty() || element.header_lines.is_some() {
        let mut text = match element.styles.is_empty() {
            true => element.text.clone(),
            false => element.styled_text(),
        };
        if let Some(lines) = element.header_lines {
            let end = text.split_inclusive('\n').take(lines).map(str::len).sum();
            let (header, rest) = text.split_at(end);
            let header = header.trim_end_matches('\n');
            let begin = if lines == 0 { "" } else { "\n" };
            text = format!("{header}{begin}{HEADER_END}\n{rest}");
        }
        section("text", &text);
    }
    if !element.fields.is_empty() {
        let mut fields = String::new();
        for field in &element.fields {
            let kind = match (field.is_shared, field.data_type) {
                // Only the name of the shared field is known here.
                (true, "other") => "shared".to_owned(),
                (true, data_type) => format!("{data_type}, {}, shared", field.editing),
                (false, data_type) => format!("{data_type}, {}", field.editing),
            };
            fields += &format!("{}: {kind}\n", field.name);
            if !field.description.is_empty() {
                fields += &format!("    description: {}\n", one_line(&field.description));
            }
            for (key, value) in field.look.lines() {
                fields += &format!("    {key}: {value}\n");
            }
            for choice in &field.choices {
                fields += &format!("    choice: {}\n", one_line(choice));
            }
        }
        section("fields", &fields);
    }
    if !element.buttons.is_empty() {
        let mut buttons = String::new();
        for button in &element.buttons {
            buttons += &format!("{}: {}\n", button.name, button.look.words());
            for (key, value) in button.lines() {
                buttons += &format!("    {key}: {value}\n");
            }
        }
        section("buttons", &buttons);
    }
    let images = image_lines(&element.images);
    if !images.is_empty() {
        section("images", &images);
    }
    if !element.embedded.is_empty() {
        section("embedded elements", &embedded_lines(&element.embedded));
    }
    if !element.hotspots.is_empty() {
        section("hotspots", &hotspot_lines(&element.hotspots));
    }
    if !element.sections.is_empty() {
        section("sections", &section_lines(&element.sections));
    }
    if !element.tables.is_empty() {
        let mut tables = String::new();
        for table in &element.tables {
            tables += &format!("{}: {}\n", table.name, table.look.words());
            for (key, value) in table.lines() {
                tables += &format!("    {key}: {}\n", one_line(&value));
            }
        }
        section("tables", &tables);
    }
    if let Some(actions) = &element.actions {
        section("actions", &actions.text());
    }
    for (heading, formula) in hide_formulas(&element.styles) {
        section(&heading, formula);
    }
    // The LotusScript of the database script is a file of its own.
    let is_file = |c: &&DesignCode| {
        element.kind == DesignKind::DatabaseScript && c.language == CodeLanguage::LotusScript
    };
    for code in element.codes.iter().filter(|c| !is_file(c)) {
        section(&heading(code), &code.source);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings() {
        let heading = |place: &str, event: &str| {
            heading(&DesignCode {
                place: place.into(),
                event: event.into(),
                language: CodeLanguage::Formula,
                source: String::new(),
                location: None,
            })
        };
        let expected = "field A, default value (formula)";
        assert_eq!(heading("field A", "default value"), expected);
        assert_eq!(heading("", "window title"), "window title (formula)");
        assert_eq!(heading("action A\nB", ""), "action A B (formula)");
        assert_eq!(heading("", ""), "formula");
    }
}
