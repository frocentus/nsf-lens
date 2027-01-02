//! The fields of all forms, which documents of a database can have. They come from
//! the database or from texts that `nsf-lens design` has written.

use std::collections::HashMap;

use nsf_core::{DesignKind, DesignSource};
use nsf_writer::FormField;

use crate::design::directory;

/// The elements that have fields.
pub const KINDS: [DesignKind; 3] = [
    DesignKind::Form,
    DesignKind::Subform,
    DesignKind::SharedField,
];

/// An element with fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Form {
    /// Such as `forms`.
    pub directory: &'static str,
    pub title: String,
    /// There can be several with the same title in different languages.
    language: String,
    aliases: Vec<String>,
    /// Each name with its type.
    fields: Vec<(String, String)>,
    subforms: Vec<String>,
}

impl Form {
    pub fn of_element(element: &DesignSource) -> Self {
        let fields = element.fields.iter();
        Self {
            directory: directory(element.kind),
            title: element.title.clone(),
            language: element.language.clone(),
            aliases: element.aliases.clone(),
            fields: fields
                .map(|f| (f.name.clone(), f.data_type.to_owned()))
                .collect(),
            subforms: subforms(element.text.lines()),
        }
    }

    /// Reads the text of an element.
    pub fn of_text(directory: &'static str, text: &str) -> Self {
        let mut form = Self {
            directory,
            title: String::new(),
            language: String::new(),
            aliases: Vec::new(),
            fields: Vec::new(),
            subforms: Vec::new(),
        };
        let mut section = "";
        for line in text.trim_start_matches('\u{FEFF}').lines() {
            if let Some(name) = line.trim_end().strip_prefix("---- ") {
                section = name.trim_end_matches([' ', '-']);
                continue;
            }
            match (section, line.split_once(": ")) {
                ("", Some(("title", title))) => form.title = title.trim_end().to_owned(),
                ("", Some(("language", code))) => form.language = code.trim_end().to_owned(),
                ("", Some(("alias", alias))) => form.aliases.push(alias.trim_end().to_owned()),
                // The lines below a field have its properties.
                ("fields", Some((name, look))) if !line.starts_with(' ') => {
                    let data_type = look.split(',').next().unwrap_or_default().trim_end();
                    form.fields.push((name.to_owned(), data_type.to_owned()));
                }
                ("text", _) => form.subforms.extend(subforms(std::iter::once(line))),
                _ => {}
            }
        }
        form
    }

    /// Whether both are the same element, perhaps with other fields.
    pub fn is_same(&self, other: &Form) -> bool {
        let key = |f: &Form| (f.directory, f.title.clone(), f.language.to_lowercase());
        key(self) == key(other)
    }

    fn has_name(&self, name: &str) -> bool {
        let mut names = std::iter::once(&self.title).chain(&self.aliases);
        names.any(|n| n.eq_ignore_ascii_case(name))
    }
}

/// The names in `[subform: Address]`.
fn subforms<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<String> {
    let pieces = lines.flat_map(|line| line.split("[subform: ").skip(1));
    let names = pieces.filter_map(|piece| Some(piece.split_once(']')?.0.to_owned()));
    names.collect()
}

/// Each field once. Those of the element `own` are marked, as well as those of its
/// subforms.
pub fn merge(forms: &[&Form], own: Option<&Form>) -> Vec<FormField> {
    let is_own = |f: &&&Form| own.is_some_and(|own| own.is_same(f));
    let mut near: Vec<&Form> = forms.iter().filter(is_own).copied().collect();
    let subform = directory(DesignKind::Subform);
    let mut at = 0;
    while let Some(form) = near.get(at) {
        let names = form.subforms.iter();
        let found = names.filter_map(|name| {
            let all = forms.iter();
            let mut all = all.filter(|f| f.directory == subform && f.has_name(name));
            let same = all.clone().find(|f| f.language == form.language);
            same.or_else(|| all.next())
        });
        for found in found.copied().collect::<Vec<_>>() {
            if !near.iter().any(|f| std::ptr::eq(*f, found)) {
                near.push(found);
            }
        }
        at += 1;
    }

    let mut list: Vec<FormField> = Vec::new();
    let mut places: HashMap<String, usize> = HashMap::new();
    for form in forms {
        let is_own = near.iter().any(|f| std::ptr::eq(*f, *form));
        for (name, data_type) in &form.fields {
            let at = *places.entry(name.to_uppercase()).or_insert_with(|| {
                list.push(FormField {
                    name: name.clone(),
                    data_type: data_type.clone(),
                    forms: Vec::new(),
                    is_own: false,
                });
                list.len() - 1
            });
            let field = &mut list[at];
            if is_own && !field.is_own {
                // The element itself knows best how it is written.
                field.name.clone_from(name);
                field.data_type.clone_from(data_type);
                field.is_own = true;
            }
            if !field.forms.contains(&form.title) {
                let place = if is_own { 0 } else { field.forms.len() };
                field.forms.insert(place, form.title.clone());
            }
        }
    }
    list
}

/// The names of the fields that documents with this form have, or of all.
pub fn names_of(forms: &[&Form], form: Option<&str>) -> Vec<String> {
    let kind = directory(DesignKind::Form);
    let form = form.and_then(|name| {
        let mut all = forms.iter();
        all.find(|f| f.directory == kind && f.has_name(name))
    });
    let fields = merge(forms, form.copied());
    let fields = fields.into_iter().filter(|f| form.is_none() || f.is_own);
    fields.map(|f| f.name).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORDER: &str = "title: Order\nalias: order\n\n---- text ----\nName: [Name]\n\
        | [subform: addr] | [subform: None]\n\n---- fields ----\nName: text, editable\n    \
        choice: a: b\nTotal: number, computed\n\n---- field Name, default value (formula) ----\n\
        x: y\n";
    const ADDRESS: &str = "title: Address\nalias: addr\n\n---- fields ----\nCity: text, editable\n";
    const MEMO: &str = "title: Memo\n\n---- fields ----\nNAME: names, editable\nBody: rich text\n";

    #[test]
    fn finds_fields() {
        let order = Form::of_text("forms", ORDER);
        assert_eq!(
            (order.title.as_str(), &order.aliases[..]),
            ("Order", &["order".to_owned()][..])
        );
        let address = Form::of_text("subforms", ADDRESS);
        let memo = Form::of_text("forms", MEMO);
        let all = [&memo, &address, &order];
        let list = |own| {
            let fields = merge(&all, own).into_iter();
            let fields = fields.map(|f| {
                let mark = if f.is_own { "*" } else { "" };
                format!("{mark}{} {} {}", f.name, f.data_type, f.forms.join("+"))
            });
            fields.collect::<Vec<_>>()
        };
        assert_eq!(
            list(None),
            [
                "NAME names Memo+Order",
                "Body rich text Memo",
                "City text Address",
                "Total number Order"
            ]
        );
        assert_eq!(
            list(Some(&order)),
            [
                "*Name text Order+Memo",
                "Body rich text Memo",
                "*City text Address",
                "*Total number Order"
            ]
        );
        let other = Form::of_text("subforms", ORDER);
        assert_eq!(list(Some(&other)), list(None));
        let other = Form::of_text("forms", &ORDER.replace("alias:", "language: de\nalias:"));
        assert!(!other.is_same(&order) && other.is_same(&other));
        assert_eq!(list(Some(&other)), list(None));
        assert_eq!(names_of(&all, Some("order")), ["Name", "City", "Total"]);
        assert_eq!(names_of(&all, Some("?")).len(), 4);
    }
}
