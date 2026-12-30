//! The scripts of a form, a subform, a view or a database, which Notes compiles
//! one after the other. The globals are like a library that all others use.

use super::constants::upper_text as upper;
use super::libraries::Loaded;
use super::{compile, CompileError, References};

/// Notes cuts longer names of the globals.
const MAX_GLOBALS_NAME: usize = 39;
const GLOBALS: &str = "(Globals)";

/// Which script of a design element it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementPart<'a> {
    Globals,
    /// The events of a form or subform.
    Form,
    /// The events of a view or folder.
    View,
    Database,
    Action,
    /// The events of the field with this name.
    Field(&'a str),
    /// A button or another hotspot.
    Button,
}

/// Compiles the scripts of one design element. As they are numbered together,
/// they have to come in the order of Notes: the globals, the events of the form
/// or view, the actions, the fields and the buttons.
pub struct ElementCompiler<'a> {
    title: &'a str,
    references: References<'a>,
    /// The name of the globals in the scripts, and their compiled form.
    globals: Option<(String, Vec<u8>)>,
    loaded: Loaded,
}

impl<'a> ElementCompiler<'a> {
    /// The title is the one of the element, with its aliases in a view.
    pub fn new(title: &'a str, references: References<'a>) -> Self {
        Self {
            title,
            references,
            globals: None,
            loaded: Loaded::default(),
        }
    }

    /// Compiles the next script. The source is the one that is stored in the
    /// element. If this fails, those that follow cannot be compiled.
    pub fn compile(&mut self, part: ElementPart, source: &str) -> Result<Vec<u8>, CompileError> {
        let name: String = GLOBALS.chars().chain(self.title.chars()).collect();
        let name: String = name.chars().take(MAX_GLOBALS_NAME).collect();
        let module = match part {
            ElementPart::Globals => upper(&name),
            ElementPart::Form => "$$$FORMSCRIPT_O".to_string(),
            ElementPart::View => "$VIEWSCRIPT_O".to_string(),
            ElementPart::Database => "$DBSCRIPT".to_string(),
            ElementPart::Action => "$V5ACTIONS".to_string(),
            ElementPart::Field(name) => format!("$${}", upper(name)),
            ElementPart::Button => "$BODY".to_string(),
        };
        let globals = self.globals.as_ref();
        let library = |wanted: &str| match globals {
            Some((name, object)) if name == wanted => Some(object.clone()),
            _ => (self.references.library)(wanted),
        };
        let references = References {
            library: &library,
            ..self.references
        };
        let hidden = globals.map(|(name, _)| &name[..]);
        let loaded = &mut self.loaded;
        let (object, libraries) = compile(source, &module, &references, hidden, loaded)?;
        match part {
            ElementPart::Globals => {
                loaded.keep_script(&module, &libraries);
                self.globals = Some((name, object.clone()));
            }
            // These stay loaded as long as the element is compiled.
            ElementPart::Form | ElementPart::View => loaded.keep_all(&libraries),
            _ => loaded.keep_some(&libraries),
        }
        Ok(object)
    }
}
