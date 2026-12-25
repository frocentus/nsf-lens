//! Documents that fit a formula.

use crate::calculated_view::{is_visible, responses_of, stored, ALL_CHILDREN, ALL_DESCENDANTS};
use crate::formula::{item_value, Expr, Function, StatementKind, Target};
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

/// What a formula changes in a document.
#[derive(Debug, Clone)]
pub struct DocumentUpdate {
    pub note: ResolvedNote,
    /// The items that get another value, by name; [`Value::Unavailable`] removes
    /// an item. Empty if the document has all these values already.
    pub fields: Vec<(String, Value)>,
}

impl Database {
    /// The documents that a formula selects, and what its `FIELD` statements and
    /// `@SetField` change in them, as if an agent of Notes ran it. The database
    /// itself stays as it is.
    ///
    /// Fails if the formula has no `SELECT`, or if it sets a field before a
    /// `SELECT` other than `SELECT @All`: Notes also changes such a field in
    /// documents that are not selected. Also fails for `@AllChildren` and
    /// `@AllDescendants`, which agents ignore, and if the formula needs something
    /// this library cannot calculate.
    pub fn updates(&self, formula: &Formula, settings: &Settings) -> Result<Vec<DocumentUpdate>> {
        let refuse = |detail: String| Error::Unsupported {
            what: "changing documents with this formula",
            detail,
        };
        let is_field = |kind: &StatementKind| match kind {
            StatementKind::Assign { target, .. } => *target == Target::Field,
            _ => false,
        };
        let sets = |value: &Expr| {
            value.any(&mut |e| matches!(e, Expr::Call(f, _) if f.name() == Some("SetField")))
        };
        let mut set_before = false;
        let mut selection = None;
        for statement in &formula.statements {
            match &statement.kind {
                StatementKind::Main { value, .. } if statement.selects() => {
                    selection = Some(value);
                    break;
                }
                StatementKind::Expression(value)
                | StatementKind::Main { value, .. }
                | StatementKind::Assign { value, .. } => {
                    set_before |= is_field(&statement.kind) || sets(value);
                }
                StatementKind::Remark(_) => {}
            }
        }
        let selection = selection.ok_or_else(|| refuse("it has no SELECT".into()))?;
        let is_all = matches!(selection, Expr::Call(f, _) if f.name() == Some("All"));
        if (set_before || sets(selection)) && !is_all {
            return Err(refuse(
                "it sets a field before the SELECT; Notes would also change the documents that \
                 are not selected. Put the SELECT first"
                    .into(),
            ));
        }
        if formula.calls(ALL_CHILDREN) || formula.calls(ALL_DESCENDANTS) {
            return Err(refuse(
                "agents ignore @AllChildren and @AllDescendants".into(),
            ));
        }

        let mut notes = self.enumerate_notes()?.notes;
        notes.retain(|n| is_visible(n, false) && !self.formula_document(n).is_empty());
        notes.sort_by_key(|n| n.rrv_identifier);
        let mut updates = Vec::new();
        for note in notes {
            let document = Searched(self.formula_document(&note));
            let result = formula.evaluate(&document, settings);
            let result =
                result.map_err(|e| refuse(format!("note 0x{:X}: {e}", note.rrv_identifier)))?;
            if !result.value.is_true() {
                continue;
            }
            let mut fields = result.fields;
            fields.retain(|(name, value)| match document.item(name) {
                Some(old) => old != *value,
                None => *value != Value::Unavailable,
            });
            updates.push(DocumentUpdate { note, fields });
        }
        Ok(updates)
    }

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
