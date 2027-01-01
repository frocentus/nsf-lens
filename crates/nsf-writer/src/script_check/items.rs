//! Suggests the items of documents, such as `document.Subject` and
//! `document.GetItemValue("Subject")`.
//!
//! A document can have any items. Likely are the fields of the forms, those that
//! the script uses elsewhere, and those that mean something to Notes.

use std::collections::HashSet;

use super::lexer::Kind;
use super::scope::Checker;
use super::suggest::{entry, text_of, ScriptName, ScriptNameKind, Suggestions, HERE};

/// A field of a form, a subform or a shared one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormField {
    pub name: String,
    /// Such as `text` or `names`.
    pub data_type: String,
    /// The titles of the elements with this field.
    pub forms: Vec<String>,
    /// Whether the script belongs to one of them.
    pub is_own: bool,
}

/// Which items can be at a place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Items {
    /// After a point, they have to be names of the language.
    Members,
    Texts,
}

/// Behind the members of the class.
const OWN_FIELD: usize = 51;
const USED_HERE: usize = 52;
const OTHER_FIELD: usize = 53;
const KNOWN_TO_NOTES: usize = 54;

/// Names with a meaning for Notes that forms often lack.
const KNOWN: [(&str, &str); 14] = [
    ("BlindCopyTo", "who gets a hidden copy of the mail"),
    ("Body", "the contents of the mail"),
    ("CopyTo", "who gets a copy of the mail"),
    ("DeliveredDate", "when the mail arrived"),
    ("Form", "the form that shows the document"),
    ("From", "the author of the mail"),
    (
        "MailOptions",
        "whether the document is sent when it is saved",
    ),
    ("PostedDate", "when the mail was sent"),
    ("Principal", "for whom the mail is sent"),
    ("ReplyTo", "who gets the answers"),
    ("ReturnReceipt", "whether the sender wants a receipt"),
    (
        "SaveOptions",
        "whether the document is saved when it is closed",
    ),
    ("SendTo", "who gets the mail"),
    ("Subject", "the subject of the mail"),
];

/// The argument of a method that is the name of an item, or a field in a form.
fn argument_of_method(name: &str) -> Option<usize> {
    Some(match name {
        "APPENDITEMVALUE"
        | "CREATEMIMEENTITY"
        | "CREATERICHTEXTITEM"
        | "FIELDAPPENDTEXT"
        | "FIELDCLEAR"
        | "FIELDCONTAINS"
        | "FIELDGETTEXT"
        | "FIELDSETTEXT"
        | "GETFIRSTITEM"
        | "GETITEMVALUE"
        | "GETITEMVALUECUSTOMDATABYTES"
        | "GETITEMVALUEDATETIMEARRAY"
        | "GETMIMEENTITY"
        | "GOTOFIELD"
        | "HASITEM"
        | "REMOVEITEM"
        | "REPLACEITEMVALUE"
        | "REPLACEITEMVALUECUSTOMDATABYTES" => 0,
        "COPYITEM" | "COPYITEMTODOCUMENT" => 1,
        _ => return None,
    })
}

impl Checker<'_> {
    /// Whether the name of an item is needed for a text. This only depends on the
    /// name of the method, as parameters for documents often have no type.
    fn is_name_of_item(&self, text: usize) -> bool {
        let Some((callee, argument)) = self.callee_around(text) else {
            return false;
        };
        let name = self.word_at(callee);
        let is_member = callee > 0 && self.is_at(callee - 1, ".");
        let is_new = callee > 0 && self.word_at(callee - 1) == "NEW";
        is_member && argument_of_method(name) == Some(argument)
            || is_new && matches!(name, "NOTESITEM" | "NOTESRICHTEXTITEM") && argument == 1
    }

    /// The name in front of the arguments in which a token is alone, and the
    /// number of this argument.
    fn callee_around(&self, at: usize) -> Option<(usize, usize)> {
        let next = self.tokens.get(at + 1);
        if next.is_some_and(|t| !t.is_end() && !t.is(",") && !t.is(")")) {
            return None;
        }
        let before = at.checked_sub(1)?;
        // `Call document.RemoveItem("a")`, but also `document.RemoveItem "a"`
        if self.tokens[before].word().is_some() {
            return Some((before, 0));
        }
        if !self.is_at(before, "(") && !self.is_at(before, ",") {
            return None;
        }
        let (mut depth, mut argument) = (0, 0);
        for place in (0..at).rev() {
            let token = &self.tokens[place];
            if token.is_end() {
                return None;
            }
            if token.is(")") {
                depth += 1;
            } else if token.is("(") && depth == 0 {
                return Some((place.checked_sub(1)?, argument));
            } else if token.is("(") {
                depth -= 1;
            } else if token.is(",") && depth == 0 {
                argument += 1;
            }
        }
        None
    }

    /// Finds the text that is the name of an item, if it is the place.
    pub fn find_item(&mut self) {
        let is_here = |kind: &Kind| matches!(kind, Kind::Text(text) if text == HERE);
        let here = self.tokens.iter().position(|t| is_here(&t.kind));
        if here.is_some_and(|at| self.is_name_of_item(at)) {
            self.is_place(Suggestions::Names(Vec::new()), true);
            self.can_be_item(Items::Texts);
        }
    }

    pub fn can_be_item(&mut self, items: Items) {
        if let Some(search) = &mut self.search {
            search.items.get_or_insert(items);
        }
    }

    /// Remembers the name of an item behind the point of a document.
    pub fn uses_item(&mut self, at: usize) {
        if self.is_here(at) {
            return;
        }
        if let Some(search) = &mut self.search {
            let name = text_of(&search.lines, &self.tokens[at]);
            search.used_items.push(name);
        }
    }

    /// Adds the names of items to those that were found.
    pub fn add_items(&mut self) {
        let Some(search) = &self.search else {
            return;
        };
        let (Some(items), Some(Suggestions::Names(names))) = (search.items, &search.place) else {
            return;
        };
        let mut seen: HashSet<String> = names.iter().map(|n| n.text.to_uppercase()).collect();
        let mut list: Vec<ScriptName> = Vec::new();
        let mut add = |name: &str, detail: &str, rank: usize, forms: &[String]| {
            if is_possible(name, items) && seen.insert(name.to_uppercase()) {
                let kind = ScriptNameKind::Field;
                let mut entry = entry(name, kind, detail.to_owned(), rank);
                entry.origin = origin(forms);
                list.push(entry);
            }
        };
        let texts = (0..self.tokens.len()).filter_map(|at| match &self.tokens[at].kind {
            Kind::Text(text) if text != HERE && self.is_name_of_item(at) => Some(text),
            _ => None,
        });
        let used: Vec<&String> = search.used_items.iter().chain(texts).collect();
        let is_used: HashSet<String> = used.iter().map(|n| n.to_uppercase()).collect();
        for field in search.sources.fields() {
            let rank = match field.is_own {
                true => OWN_FIELD,
                false if is_used.contains(&field.name.to_uppercase()) => USED_HERE,
                false => OTHER_FIELD,
            };
            add(&field.name, &field.data_type, rank, &field.forms);
        }
        for name in used {
            add(name, "", USED_HERE, &[]);
        }
        for (name, meaning) in KNOWN {
            add(name, meaning, KNOWN_TO_NOTES, &[]);
        }
        if let Some(Suggestions::Names(names)) = self.search.as_mut().and_then(|s| s.place.as_mut())
        {
            names.extend(list);
        }
    }
}

fn is_possible(name: &str, items: Items) -> bool {
    let is_first = |c: char| c.is_alphabetic() || c == '_';
    let is_name = name.starts_with(is_first) && name.chars().all(|c| is_first(c) || c.is_numeric());
    !name.is_empty() && (is_name || items == Items::Texts)
}

/// Some fields are in very many forms.
fn origin(forms: &[String]) -> String {
    match forms {
        [first, second, third, _, ..] => {
            let more = forms.len() - 3;
            format!("{first}, {second}, {third} and {more} more")
        }
        _ => forms.join(", "),
    }
}

#[cfg(test)]
mod tests {
    use super::super::java::JavaTypes;
    use super::super::{Found, ScriptChecker, Sources};
    use super::*;

    struct Forms;

    impl Sources for Forms {
        fn library(&self, _name: &str) -> Found {
            Found::Unknown
        }

        fn fields(&self) -> Vec<FormField> {
            let field = |name: &str, forms: &[&str], is_own| FormField {
                name: name.to_owned(),
                data_type: "text".to_owned(),
                forms: forms.iter().map(|f| (*f).to_owned()).collect(),
                is_own,
            };
            vec![
                field("Customer", &["Order"], false),
                field("Status", &["Order", "Memo"], true),
                field("$Fonts", &["Order"], false),
                field("Created", &["Order"], false),
                field("subject", &["A", "B", "C", "D", "E"], false),
            ]
        }
    }

    impl JavaTypes for Forms {
        fn result(&self, _: &str, _: &str, _: usize, _: bool) -> Option<String> {
            None
        }

        fn property(&self, _: &str, _: &str) -> Option<String> {
            None
        }
    }

    fn names(lines: &str) -> Vec<ScriptName> {
        let script = format!(
            "Sub Test(thing, doc As NotesDocument, ui As NotesUIDocument)\n{lines}\n\
             doc.Later = doc.Customer(0)\nthing.ReplaceItemValue \"Used Name\", 1\nEnd Sub\n"
        );
        let before = &script[..script.find('^').unwrap()];
        let from = before.rfind('\n').unwrap() + 1;
        let place = (before.matches('\n').count(), before.len() - from);
        let script = script.replace('^', "");
        let spot = ScriptChecker::default().suggest_in_script(&script, place, &Forms, &Forms);
        match spot.map(|s| s.place) {
            Some(Suggestions::Names(mut names)) => {
                names.sort_by_key(|n| n.rank);
                names
            }
            _ => Vec::new(),
        }
    }

    fn fields(lines: &str) -> String {
        let names = names(lines);
        let names = names.iter().filter(|n| n.kind == ScriptNameKind::Field);
        let names: Vec<_> = names.take(6).map(|n| n.text.as_str()).collect();
        names.join(" ")
    }

    #[test]
    fn suggests_items_of_documents() {
        let members = "Status Customer Later subject BlindCopyTo Body";
        for lines in [
            "doc.^",
            "Print doc.Cust^omer(0)",
            "ui.Document.^ = 1",
            "With doc\n.^\nEnd With",
            "Set thing = doc\nthing.^",
        ] {
            // The ones that the script uses come before those of other forms.
            assert_eq!(fields(lines), members, "{lines}");
        }
        let list = names("doc.^");
        let find = |name: &str| {
            let same = list.iter().filter(|n| n.text.eq_ignore_ascii_case(name));
            same.collect::<Vec<_>>()
        };
        // The property of the class is meant.
        assert_eq!(find("Created").len(), 1);
        assert_eq!(find("Created")[0].detail, "Variant (read-only)");
        let origin = |name: &str| find(name)[0].origin.clone();
        assert_eq!(origin("Status"), "Order, Memo");
        assert_eq!(origin("Subject"), "A, B, C and 2 more");
        assert_eq!(fields("ui.^"), "");
        assert_eq!(fields("^"), "");
    }

    #[test]
    fn suggests_items_in_texts() {
        for lines in [
            "Print doc.GetItemValue(\"^\")(0)",
            "Print thing.GetItemValue(\"Cu^stomer\")(0)",
            "thing.ReplaceItemValue \"^\", 1",
            "Call thing.ReplaceItemValue(\"^",
            "Call ui.FieldSetText(\"^\", f(1, 2))",
            "ui.GotoField \"^\"",
            "Dim body As New NotesRichTextItem(doc, \"^\")",
            "Call doc.CopyItem(f(1, 2), \"^\")",
            "If doc.HasItem(\"^\") Then Print 1",
        ] {
            let found = fields(lines);
            assert!(found.starts_with("Status "), "{lines}: {found}");
            let all = names(lines);
            let has = |name: &str| all.iter().any(|n| n.text == name);
            assert!(has("$Fonts") && has("Used Name") && has("Later"), "{lines}");
            assert!(!has("AllDocuments") && !has(HERE), "{lines}");
        }
        for lines in [
            "Print \"^\"",
            "Print doc.GetItemValue(\"a\" & \"^\")",
            "Call doc.ReplaceItemValue(\"a\", \"^\")",
            "Print HasItem(\"^\")",
            "Call doc.CopyItem(\"^\", \"\")",
            "' doc.HasItem(\"^\")",
        ] {
            assert_eq!(names(lines), [], "{lines}");
        }
    }
}
