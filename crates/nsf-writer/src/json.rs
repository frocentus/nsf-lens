//! Documents as JSON, in the form that `nsf-lens export --plain` writes.

use nsf_core::{NameKind, TimeEntry, Timedate, Value as FieldData};
use serde_json::{Map, Value};

use crate::import::{DocumentInput, InputValue};

const UNIVERSAL_ID: &str = "@unid";
const NAME: &str = "@id";
const PARENT: &str = "@response_to";
const PROFILE: &str = "@profile";
const OMITTED: &str = "@omitted";
const FILES: &str = "@files";

/// Reads documents for [`crate::import_documents`] from JSON: an object, or an
/// array of them, with the fields by name.
///
/// | JSON | value |
/// |---|---|
/// | `"text"`, `["a", "b"]` | text, list of texts |
/// | `42.5`, `[1, 2]` | number, list of numbers |
/// | `{"time": "2024-07-15"}` or an array of them | date, time or moment as in [`Timedate::from_iso8601`]; with `/` a range |
/// | `{"rich_text": "…"}` | rich text without formats |
/// | `{"long_text": "…"}` | text that does not count towards the size of the document |
/// | `{"names": "…"}`, `{"readers": […]}`, `{"authors": […]}` | users and groups: their names, who may read or who may change the document |
/// | `null` | the field is removed |
///
/// `@unid` is the universal ID of a document, `@id` any name for a new one, and
/// `@response_to` one of the two of another document. `@profile` is the name of a
/// profile document, or an array with its name and its user. Nothing is done with
/// `@omitted` and `@files`, the names of fields and files that are not in the JSON.
pub fn documents_from_json(json: &str) -> Result<Vec<DocumentInput>, String> {
    let json = json.trim_start_matches('\u{FEFF}');
    let json: Value = serde_json::from_str(json).map_err(|e| format!("no valid JSON: {e}"))?;
    let documents = match json {
        Value::Array(list) => list,
        object => vec![object],
    };
    let documents = documents.into_iter().enumerate();
    let document = |(n, value)| match value {
        Value::Object(map) => document(map).map_err(|e| format!("document {}: {e}", n + 1)),
        _ => Err(format!("document {} is no object with fields", n + 1)),
    };
    documents.map(document).collect()
}

fn document(map: Map<String, Value>) -> Result<DocumentInput, String> {
    let mut out = DocumentInput::default();
    for (name, value) in map {
        match (name.as_str(), value) {
            (UNIVERSAL_ID, Value::String(id)) => out.universal_id = Some(id),
            (NAME, Value::String(id)) => out.name = Some(id),
            (PARENT, Value::String(id)) => out.parent = Some(id),
            (PROFILE, Value::String(name)) => out.profile = Some((name, String::new())),
            (PROFILE, Value::Array(names)) => match &names[..] {
                [Value::String(name), Value::String(user)] => {
                    out.profile = Some((name.clone(), user.clone()));
                }
                _ => return Err(format!("'{PROFILE}' needs a name, or a name and a user")),
            },
            (OMITTED, Value::Array(names)) => {
                let names = names.iter().filter_map(Value::as_str);
                out.omitted.extend(names.map(String::from));
            }
            (FILES, Value::Array(files)) => {
                if !files.is_empty() {
                    out.omitted.push(FILES.into());
                }
            }
            (name, _) if name.starts_with('@') => {
                return Err(format!("'{name}' is unknown or no text"));
            }
            (field, value) => {
                if let Value::Object(object) = &value {
                    if object.get("incomplete") == Some(&Value::Bool(true)) {
                        out.omitted.push(field.to_owned());
                    }
                }
                let value = field_value(&value).ok_or_else(|| {
                    let mut text = value.to_string();
                    if text.chars().count() > 60 {
                        text = text.chars().take(60).chain(['…']).collect();
                    }
                    format!("field '{field}' has a value of an unknown kind: {text}")
                })?;
                out.fields.push((name, value));
            }
        }
    }
    Ok(out)
}

fn field_value(value: &Value) -> Option<InputValue> {
    let data = match value {
        Value::Null => FieldData::Unavailable,
        Value::String(text) => FieldData::text(text.as_str()),
        Value::Number(number) => FieldData::number(number.as_f64()?),
        Value::Array(list) => match list.first()? {
            Value::String(_) => {
                let list = list.iter().map(|v| v.as_str().map(String::from));
                FieldData::Text(list.collect::<Option<_>>()?)
            }
            Value::Number(_) => {
                FieldData::Number(list.iter().map(Value::as_f64).collect::<Option<_>>()?)
            }
            _ => FieldData::Time(list.iter().map(time).collect::<Option<_>>()?),
        },
        Value::Object(object) => {
            let text = |key| Some(object.get(key)?.as_str()?.to_owned());
            let known = object
                .keys()
                .all(|key| key == "rich_text" || key == "incomplete");
            if let Some(text) = text("rich_text").filter(|_| known) {
                return Some(InputValue::RichText(text));
            }
            for (key, kind) in [
                ("names", NameKind::Names),
                ("readers", NameKind::Readers),
                ("authors", NameKind::Authors),
            ] {
                if let Some(names) = object.get(key).filter(|_| object.len() == 1) {
                    let names: Vec<String> = match names {
                        Value::String(name) => vec![name.clone()],
                        Value::Array(list) => {
                            let names = list.iter().map(|v| v.as_str().map(String::from));
                            names.collect::<Option<_>>()?
                        }
                        _ => return None,
                    };
                    return Some(InputValue::Names(kind, names));
                }
            }
            if let Some(text) = text("long_text").filter(|_| object.len() == 1) {
                return Some(InputValue::LongText(text));
            }
            FieldData::Time(vec![time(value)?])
        }
        Value::Bool(_) => return None,
    };
    Some(InputValue::Value(data))
}

fn time(value: &Value) -> Option<TimeEntry> {
    let object = value.as_object().filter(|o| o.len() == 1)?;
    match object.get("time")?.as_str()? {
        "" => Some(TimeEntry::One(Timedate::EMPTY)),
        text => TimeEntry::from_iso8601(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(json: &str) -> Option<InputValue> {
        field_value(&serde_json::from_str(json).unwrap())
    }

    #[test]
    fn values_of_all_kinds() {
        let data = |v| Some(InputValue::Value(v));
        let list = |a: &str, b: &str| FieldData::Text(vec![a.into(), b.into()]);
        assert_eq!(value("\"a\""), data(FieldData::text("a")));
        assert_eq!(value("[\"a\", \"b\"]"), data(list("a", "b")));
        assert_eq!(value("1.5"), data(FieldData::number(1.5)));
        assert_eq!(value("[1, 2]"), data(FieldData::Number(vec![1.0, 2.0])));
        assert_eq!(value("null"), data(FieldData::Unavailable));
        let day = Timedate::from_iso8601("2024-07-15").unwrap();
        assert_eq!(
            value(r#"{"time": "2024-07-15"}"#),
            data(FieldData::time(day))
        );
        let range = TimeEntry::Range(day, day);
        let expected = data(FieldData::Time(vec![TimeEntry::One(day), range]));
        let json = r#"[{"time": "2024-07-15"}, {"time": "2024-07-15/2024-07-15"}]"#;
        assert_eq!(value(json), expected);
        let rich = Some(InputValue::RichText("a".into()));
        assert_eq!(value(r#"{"rich_text": "a"}"#), rich);
        let readers = Some(InputValue::Names(NameKind::Readers, vec!["a".into()]));
        assert_eq!(value(r#"{"readers": "a"}"#), readers);
        assert_eq!(value(r#"{"readers": ["a"]}"#), readers);
        for wrong in [
            "true",
            "[]",
            "[1, \"a\"]",
            "{\"time\": \"tomorrow\"}",
            "{\"text\": \"a\"}",
        ] {
            assert_eq!(value(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn documents_have_references_and_fields() {
        let json = r#"[{"@id": "a", "Form": "F"}, {"@response_to": "a", "@omitted": ["Body"]}]"#;
        let documents = documents_from_json(json).unwrap();
        assert_eq!(documents[0].name.as_deref(), Some("a"));
        assert_eq!(documents[0].fields.len(), 1);
        assert_eq!(documents[1].parent.as_deref(), Some("a"));
        assert_eq!(documents[1].omitted, ["Body"]);
        assert_eq!(documents_from_json(r#"{"Form": "F"}"#).unwrap().len(), 1);
        for wrong in ["", "3", "[3]", r#"{"@unknown": "a"}"#, r#"{"a": true}"#] {
            assert!(documents_from_json(wrong).is_err(), "{wrong}");
        }
    }
}
