//! What an editor shows of the names that LotusScript can have at a place.

use nsf_writer::{ScriptName, ScriptNameKind};

use crate::java_suggestions::{Kind, Suggestion};

pub fn suggestion(name: ScriptName) -> Suggestion {
    let kind = match name.kind {
        ScriptNameKind::Variable => Kind::Variable,
        ScriptNameKind::Constant => Kind::Constant,
        ScriptNameKind::Function => Kind::Function,
        ScriptNameKind::Field => Kind::Field,
        ScriptNameKind::Property => Kind::Property,
        ScriptNameKind::Method => Kind::Method,
        ScriptNameKind::Class => Kind::Class,
        ScriptNameKind::Type => Kind::Struct,
        ScriptNameKind::Event => Kind::Event,
        ScriptNameKind::Label => Kind::Reference,
        ScriptNameKind::Library => Kind::Module,
        ScriptNameKind::Keyword => Kind::Keyword,
    };
    let mut suggestion = Suggestion::new(name.text, kind, name.detail, name.rank);
    if !name.origin.is_empty() {
        suggestion.forms.push(format!("From {}", name.origin));
    }
    suggestion
}
