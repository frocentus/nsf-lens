//! The page that leads to all others: documents by form, the newest first, with
//! the responses below the document they belong to.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

use nsf_core::{escape_html, Timedate};

/// Longer threads are closed at first, so that the page stays clear.
const MAX_OPEN: usize = 20;

pub const CSS: &str = "\
.list,.list ul{list-style:none;margin:0;padding:0}.list ul{padding-left:1.5em}\
.list li{margin:3px 0}.list .leaf{padding-left:1em}.list summary{cursor:pointer}\
.list .more{color:#555}.list .date{color:#555;margin-right:.8em}";

#[derive(Debug, Clone, Default)]
pub struct Entry {
    /// Name of the page.
    pub file: String,
    pub title: String,
    pub form: String,
    pub created: Option<Timedate>,
    pub unid: String,
    /// Universal ID of the document that this one is a response to.
    pub parent: Option<String>,
}

impl Entry {
    fn time(&self) -> Option<(i64, u8)> {
        let clock = self.created?.as_clock()?;
        Some((clock.unix_seconds_utc, clock.centiseconds))
    }
}

/// The documents and their responses as positions in a list of entries.
struct Threads {
    /// Documents to show at the top, because they are no response or because
    /// the document they belong to is missing.
    tops: Vec<usize>,
    /// The oldest first.
    responses: Vec<Vec<usize>>,
    /// Number of documents below each one.
    sizes: Vec<usize>,
}

impl Threads {
    fn new(entries: &[Entry]) -> Self {
        let places: HashMap<&str, usize> = entries
            .iter()
            .enumerate()
            .map(|(i, e)| (e.unid.as_str(), i))
            .collect();
        let mut parents: Vec<Option<usize>> = entries
            .iter()
            .map(|e| places.get(e.parent.as_deref()?).copied())
            .collect();
        // Damaged documents could be responses to each other. The state is the
        // number of the walk that came by, so each is passed only once.
        let mut passed = vec![0; entries.len()];
        for start in 0..entries.len() {
            let mut at = start;
            while passed[at] == 0 {
                passed[at] = start + 1;
                match parents[at] {
                    Some(parent) if passed[parent] == start + 1 => parents[at] = None,
                    Some(parent) => at = parent,
                    None => {}
                }
            }
        }
        let mut out = Self {
            tops: Vec::new(),
            responses: vec![Vec::new(); entries.len()],
            sizes: vec![0; entries.len()],
        };
        for (i, parent) in parents.iter().enumerate() {
            match parent {
                Some(parent) => out.responses[*parent].push(i),
                None => out.tops.push(i),
            }
        }
        for responses in &mut out.responses {
            responses.sort_by_key(|&i| entries[i].time());
        }
        // Each document comes after the one it belongs to.
        let mut order = out.tops.clone();
        let mut next = 0;
        while next < order.len() {
            order.extend(&out.responses[order[next]]);
            next += 1;
        }
        for i in order.into_iter().rev() {
            if let Some(parent) = parents[i] {
                out.sizes[parent] += out.sizes[i] + 1;
            }
        }
        out
    }
}

/// The contents of the page.
pub fn render(entries: &[Entry]) -> String {
    let threads = Threads::new(entries);
    let mut forms: BTreeMap<(bool, String, &str), Vec<usize>> = BTreeMap::new();
    for &i in &threads.tops {
        let form = entries[i].form.as_str();
        // Documents without a form come last.
        let key = (form.is_empty(), form.to_lowercase(), form);
        forms.entry(key).or_default().push(i);
    }
    let heading = |form: &str| match form {
        "" => "Without a form".to_owned(),
        form => escape_html(form),
    };
    let count = |tops: &[usize]| {
        let below: usize = tops.iter().map(|&i| threads.sizes[i]).sum();
        tops.len() + below
    };
    let mut out = String::new();
    if forms.len() > 1 {
        out.push_str("<ul>\n");
        for (number, ((_, _, form), tops)) in forms.iter().enumerate() {
            let (form, count) = (heading(form), count(tops));
            let _ = writeln!(
                out,
                "<li><a href=\"#form{number}\">{form}</a> ({count})</li>"
            );
        }
        out.push_str("</ul>\n");
    }
    for (number, ((_, _, form), tops)) in forms.iter_mut().enumerate() {
        tops.sort_by_key(|&i| std::cmp::Reverse(entries[i].time()));
        let (heading, count) = (heading(form), count(tops));
        let _ = writeln!(out, "<h2 id=\"form{number}\">{heading} ({count})</h2>");
        out.push_str("<ul class=\"list\">\n");
        for &top in tops.iter() {
            thread(entries, &threads, top, form, &mut out);
        }
        out.push_str("</ul>\n");
    }
    out
}

/// A document with everything below it. Threads can be deep, so this does not
/// call itself.
fn thread(entries: &[Entry], threads: &Threads, top: usize, form: &str, out: &mut String) {
    enum Step {
        Begin(usize),
        End,
    }
    let mut steps = vec![Step::Begin(top)];
    while let Some(step) = steps.pop() {
        let Step::Begin(i) = step else {
            out.push_str("</ul></details></li>\n");
            continue;
        };
        let line = line(&entries[i], i == top, form);
        match threads.sizes[i] {
            0 => {
                let _ = writeln!(out, "<li class=\"leaf\">{line}</li>");
            }
            size => {
                let open = if size <= MAX_OPEN { " open" } else { "" };
                let responses = if size == 1 { "response" } else { "responses" };
                let _ = writeln!(
                    out,
                    "<li><details{open}><summary>{line} \
                     <span class=\"more\">({size} {responses})</span></summary><ul>"
                );
                steps.push(Step::End);
                steps.extend(threads.responses[i].iter().rev().map(|&r| Step::Begin(r)));
            }
        }
    }
}

fn line(entry: &Entry, is_top: bool, form: &str) -> String {
    let date = entry.created.and_then(|t| t.iso8601()).unwrap_or_default();
    let (file, title) = (escape_html(&entry.file), escape_html(&entry.title));
    let mut out = format!(
        "<span class=\"date\">{}</span><a href=\"{file}\">{title}</a>",
        minute(&date)
    );
    if entry.form != form && !entry.form.is_empty() {
        let _ = write!(
            out,
            " <span class=\"more\">{}</span>",
            escape_html(&entry.form)
        );
    }
    if is_top && entry.parent.is_some() {
        out.push_str(" <span class=\"more\">(response to a document that is not here)</span>");
    }
    out
}

/// Date and time without seconds and time zone.
pub fn minute(iso: &str) -> String {
    iso.chars().take(16).collect::<String>().replace('T', " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A document created on a day of December.
    fn entry(unid: &str, form: &str, day: u32, parent: Option<&str>) -> Entry {
        Entry {
            file: format!("{unid}.html"),
            title: unid.to_uppercase(),
            form: form.into(),
            created: Timedate::from_iso8601(&format!("2026-12-{day:02}T10:00Z")),
            unid: unid.into(),
            parent: parent.map(str::to_owned),
        }
    }

    /// The titles in their order, with an indentation of `-`.
    fn outline(html: &str) -> Vec<String> {
        let mut depth = 0;
        let mut out = Vec::new();
        for line in html.lines().filter(|l| !l.contains("href=\"#")) {
            if let Some((_, rest)) = line.split_once(".html\">") {
                let title = rest.split('<').next().unwrap();
                out.push(format!("{}{title}", "-".repeat(depth)));
            } else if let Some((_, rest)) = line.split_once("<h2 id=") {
                out.push(rest.split(['>', '<']).nth(1).unwrap().to_owned());
            }
            depth += line.matches("<details").count();
            depth -= line.matches("</details").count();
        }
        assert_eq!(depth, 0);
        out
    }

    #[test]
    fn documents_are_grouped_and_sorted() {
        let html = render(&[
            entry("a", "Memo", 1, None),
            entry("b", "", 1, None),
            entry("c", "Memo", 3, None),
            entry("d", "Reply", 5, Some("a")),
            entry("e", "Reply", 4, Some("a")),
            entry("f", "Memo", 6, Some("e")),
            entry("g", "customer <1>", 1, Some("missing")),
        ]);
        assert_eq!(
            outline(&html),
            [
                "customer &lt;1&gt; (1)",
                "G",
                "Memo (5)",
                "C",
                "A",
                "-E",
                "--F",
                "-D",
                "Without a form (1)",
                "B"
            ]
        );
        assert!(html.contains(
            "<details open><summary><span class=\"date\">2026-12-01 10:00</span>\
             <a href=\"a.html\">A</a> <span class=\"more\">(3 responses)</span>"
        ));
        assert!(html.contains("E</a> <span class=\"more\">Reply</span>"));
        assert!(html.contains("G</a> <span class=\"more\">(response to a document"));
        assert_eq!(html.matches("<a href=\"#form").count(), 3);
    }

    #[test]
    fn no_document_is_lost_in_a_circle() {
        let html = render(&[
            entry("a", "", 1, Some("c")),
            entry("b", "", 2, Some("a")),
            entry("c", "", 3, Some("b")),
            entry("d", "", 4, Some("d")),
            entry("e", "", 5, Some("c")),
        ]);
        let mut titles: Vec<_> = outline(&html)[1..]
            .iter()
            .map(|t| t.trim_start_matches('-').to_owned())
            .collect();
        titles.sort();
        assert_eq!(titles, ["A", "B", "C", "D", "E"]);
    }

    #[test]
    fn long_and_deep_threads_are_closed() {
        let id = |i: usize| format!("x{i}");
        let entries: Vec<_> = (0..50_000)
            .map(|i| entry(&id(i), "", 1, i.checked_sub(1).map(id).as_deref()))
            .collect();
        let html = render(&entries);
        assert_eq!(html.matches("<details open>").count(), MAX_OPEN);
        assert_eq!(html.matches("<details>").count(), 49_999 - MAX_OPEN);
        assert_eq!(html.matches("</details>").count(), 49_999);
    }
}
