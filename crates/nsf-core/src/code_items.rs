//! The formulas and scripts that are an item of their own in a design element.

use crate::design::{CodeLanguage, DesignKind};

const FORM: u8 = 1;
const SUBFORM: u8 = 2;
const PAGE: u8 = 4;
const VIEW: u8 = 8;
const DATABASE: u8 = 16;
const WITH_TEXT: u8 = FORM | SUBFORM | PAGE;
/// Only found in elements, not known to Designer.
const NOWHERE: u8 = 0;

/// A formula or script of an element as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodeItem {
    /// The item that has it.
    pub item: &'static str,
    /// As in [`DesignCode::place`](crate::DesignCode::place).
    pub place: &'static str,
    /// As in [`DesignCode::event`](crate::DesignCode::event).
    pub event: &'static str,
    pub language: CodeLanguage,
    kinds: u8,
}

impl CodeItem {
    /// As in the text of the element.
    pub fn heading(&self) -> String {
        let place = match (self.place, self.event) {
            ("", event) => event,
            (place, _) => place,
        };
        match (self.language, place) {
            (CodeLanguage::Formula, place) => format!("{place} (formula)"),
            (_, "") => "LotusScript".to_owned(),
            (_, place) => format!("{place} (LotusScript)"),
        }
    }
}

const fn formula(item: &'static str, event: &'static str, kinds: u8) -> CodeItem {
    CodeItem {
        item,
        place: "",
        event,
        language: CodeLanguage::Formula,
        kinds,
    }
}

const fn script(item: &'static str, place: &'static str, kinds: u8) -> CodeItem {
    CodeItem {
        item,
        place,
        event: "",
        language: CodeLanguage::LotusScript,
        kinds,
    }
}

/// In the order in which the text of an element has them.
pub(crate) const CODE_ITEMS: [CodeItem; 51] = [
    formula("$WINDOWTITLE", "window title", FORM | PAGE),
    formula("$FormFormula", "form", VIEW),
    formula("$AppHelpFormula", "help request", WITH_TEXT | VIEW),
    formula("$HTMLHeadTag", "HTML head", FORM | PAGE),
    formula("$HTMLBodyTag", "HTML body", FORM | PAGE),
    formula("$WEBQueryOpen", "web query open", FORM),
    formula("$WEBQuerySave", "web query save", FORM),
    formula("$$FormAction0", "query open", WITH_TEXT),
    formula("$$FormAction1", "post open", WITH_TEXT),
    formula("$$FormAction2", "query close", WITH_TEXT),
    formula("$$FormAction3", "query mode change", FORM | SUBFORM),
    formula("$$FormAction4", "post mode change", FORM | SUBFORM),
    formula("$$FormAction9", "query recalc", WITH_TEXT),
    formula("$$FormAction5", "post recalc", WITH_TEXT),
    formula("$$FormAction6", "query save", FORM | SUBFORM),
    formula("$$FormAction7", "post save", FORM | SUBFORM),
    formula("$$FormActionA", "query send", FORM | SUBFORM),
    formula("$$FormAction8", "post send", FORM | SUBFORM),
    formula("$$FormActionC", "load", WITH_TEXT),
    formula("$$FormActionD", "unload", WITH_TEXT),
    formula("$$FormActionE", "submit", FORM),
    formula("$$FormActionB", "form action B", NOWHERE),
    formula("$ViewAction0", "query open", VIEW),
    formula("$ViewAction1", "post open", VIEW),
    formula("$ViewAction2", "region double click", VIEW),
    formula("$ViewAction3", "query open document", VIEW),
    formula("$ViewAction4", "query recalc", VIEW),
    formula("$ViewAction5", "query add to folder", VIEW),
    formula("$ViewAction6", "query paste", VIEW),
    formula("$ViewAction7", "post paste", VIEW),
    formula("$ViewAction8", "query drag drop", VIEW),
    formula("$ViewAction9", "post drag drop", VIEW),
    formula("$ViewActionB", "query entry resize", VIEW),
    formula("$ViewActionC", "post entry resize", VIEW),
    formula("$ViewActionA", "query close", VIEW),
    formula("$DBAction0", "query open", DATABASE),
    formula("$DBAction1", "post open", DATABASE),
    formula("$DBAction4", "query document delete", DATABASE),
    formula("$DBAction2", "post document delete", DATABASE),
    formula("$DBAction5", "query document undelete", DATABASE),
    formula("$DBAction6", "query drag drop", DATABASE),
    formula("$DBAction7", "post drag drop", DATABASE),
    formula("$DBAction8", "query drop to archive", DATABASE),
    formula("$DBAction9", "post drop to archive", DATABASE),
    formula("$DBAction3", "query close", DATABASE),
    script("$Script", "globals", WITH_TEXT),
    script("$$FormScript", "", WITH_TEXT),
    script("$ViewGlobalScript", "globals", VIEW),
    script("$ViewScript", "", VIEW),
    script("$DBScript", "", DATABASE),
    script("$ScriptLib", "", NOWHERE),
];

impl DesignKind {
    /// The formulas and scripts that elements of this kind can have as a whole.
    pub fn code_items(self) -> impl Iterator<Item = &'static CodeItem> {
        let bit = match self {
            DesignKind::Form => FORM,
            DesignKind::Subform => SUBFORM,
            DesignKind::Page => PAGE,
            DesignKind::View | DesignKind::Folder => VIEW,
            DesignKind::DatabaseScript => DATABASE,
            _ => NOWHERE,
        };
        CODE_ITEMS.iter().filter(move |i| i.kinds & bit != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_heading_is_there_once() {
        use DesignKind::*;
        for (kind, count) in [
            (Form, 22),
            (Subform, 16),
            (Page, 13),
            (View, 17),
            (DatabaseScript, 11),
        ] {
            let mut headings: Vec<String> = kind.code_items().map(CodeItem::heading).collect();
            assert_eq!(headings.len(), count, "{kind:?}");
            assert!(headings.contains(&"LotusScript".to_owned()));
            headings.sort();
            headings.dedup();
            assert_eq!(headings.len(), count, "{kind:?}");
        }
        assert_eq!(Image.code_items().count(), 0);
    }
}
