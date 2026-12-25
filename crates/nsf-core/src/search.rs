//! Documents that fit a formula.

use crate::calculated_view::{is_visible, responses_of, stored, ALL_CHILDREN, ALL_DESCENDANTS};
use crate::formula::{item_value, Function};
use crate::{
    Database, Error, EvaluationError, FieldKind, Formula, FormulaDocument, NoteDocument,
    ResolvedNote, Result, Settings, Value, ViewValue,
};

/// A document outside of a view.
struct Searched<'a>(NoteDocument<'a>);

impl FormulaDocument for Searched<'_> {
    fn item(&self, name: &str) -> Option<Value> {
        self.0.item(name)
    }

    fn function(&self, function: Function, arguments: &[Value]) -> Option<Value> {
        match function.name() {
            Some("AllChildren" | "AllDescendants") => Some(Value::number(0.0)),
            Some("ViewTitle") => Some(Value::text("")),
            _ => self.0.function(function, arguments),
        }
    }
}

impl Database {
    /// The documents for which the formula is true, by note ID, as
    /// `NotesDatabase.Search` finds them: without profile documents and what is
    /// in the trash. The formula can have a `SELECT`. As in views,
    /// `@AllChildren` and `@AllDescendants` add the responses to what is found.
    ///
    /// Fails if the formula needs something this library cannot calculate.
    pub fn search(&self, formula: &Formula, settings: &Settings) -> Result<Vec<ResolvedNote>> {
        let mut notes = self.enumerate_notes()?.notes;
        notes.retain(|n| is_visible(n, false) && !self.formula_document(n).is_empty());
        let mut found = Vec::new();
        for note in &notes {
            let result = self.evaluate(note, formula, settings);
            let result = result.map_err(|e| Error::Unsupported {
                what: "calculation of the formula",
                detail: format!("note 0x{:X}: {e}", note.rrv_identifier),
            })?;
            found.push(result.is_true());
        }
        let descendants = formula.calls(ALL_DESCENDANTS);
        if descendants || formula.calls(ALL_CHILDREN) {
            let parents = self.parents(&notes.iter().collect::<Vec<_>>());
            for at in responses_of(&found, &parents, descendants) {
                found[at] = true;
            }
        }
        let notes = notes.into_iter().zip(found);
        let mut notes: Vec<_> = notes.filter(|(_, found)| *found).map(|(n, _)| n).collect();
        notes.sort_by_key(|n| n.rrv_identifier);
        Ok(notes)
    }

    /// The value of a formula for a document that is not shown in a view.
    pub fn evaluate(
        &self,
        note: &ResolvedNote,
        formula: &Formula,
        settings: &Settings,
    ) -> std::result::Result<Value, EvaluationError> {
        let document = Searched(self.formula_document(note));
        Ok(formula.evaluate(&document, settings)?.value)
    }
}

impl ViewValue {
    /// The value as the index of a view would store it. `None` for values that
    /// are too large for it, and for those that views do not have.
    pub fn new(value: &Value) -> Option<Self> {
        stored(value)
    }

    /// The value as formulas see it. `None` if it is damaged.
    pub fn value(&self) -> Option<Value> {
        match self.is_unavailable() {
            true => Some(Value::Unavailable),
            false => item_value(&self.item(), FieldKind::Unknown),
        }
    }
}
