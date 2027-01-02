//! A compiler for a part of LotusScript that works without Notes.
//!
//! It makes the same bytes as Notes 14.5. Everything that is not known to be
//! the same is an error. The format is described in `docs/format-notes.md`.

mod builtins;
pub mod class_constants;
pub(crate) mod classes;
mod codegen;
mod constants;
mod element;
mod lexer;
mod libraries;
mod object;
mod parser;
mod precise;
mod syntax;
pub(crate) mod types;

pub(crate) use constants::upper_text;
pub use element::{ElementCompiler, ElementPart};
pub(crate) use lexer::PLATFORMS;

/// Why a script cannot be compiled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompileError {
    /// The line of the stored source, from 1. For an included file, it is the
    /// line of `%INCLUDE`.
    pub line: usize,
    /// The name of the included file, and the line in it.
    pub included: Option<(String, usize)>,
    pub message: String,
}

impl CompileError {
    fn new(line: usize, message: &str) -> Self {
        Self {
            line,
            included: None,
            message: message.to_string(),
        }
    }
}

impl std::fmt::Display for CompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: ", self.line)?;
        if let Some((file, line)) = &self.included {
            write!(f, "{file}, line {line}: ")?;
        }
        f.write_str(&self.message)
    }
}

impl std::error::Error for CompileError {}

/// The name that Notes gives to the script of an agent.
pub const AGENT_MODULE: &str = "$ASSISTACTION";

/// What a script needs in addition to its own source. The functions get the
/// name as it is written in the script.
#[derive(Clone, Copy)]
pub struct References<'a> {
    /// Returns the compiled form of a script library, which is needed for
    /// `Use`: the values of all its items `$ScriptLib_O`, one after the other.
    pub library: &'a dyn Fn(&str) -> Option<Vec<u8>>,
    /// Whether this is a script library with Java code. Notes finds its classes
    /// when the script runs, so nothing of it is needed.
    pub java: &'a dyn Fn(&str) -> bool,
    /// Returns the text of a file, which is needed for `%INCLUDE`.
    pub include: &'a dyn Fn(&str) -> Option<String>,
    /// Compiles the formula of an `Evaluate`, or says what is wrong with it.
    pub formula: &'a dyn Fn(&str) -> Result<Vec<u8>, String>,
}

impl References<'_> {
    /// For scripts that need nothing.
    pub const NONE: References<'static> = References {
        library: &|_| None,
        java: &|_| false,
        include: &|_| None,
        formula: &|_| Err("there is no compiler for formulas".into()),
    };
}

/// Compiles the source as it is stored in a design element, with the lines
/// that begin each of its parts. `module` is the name of the script library in
/// upper case, or [`AGENT_MODULE`].
///
pub fn compile_script(
    source: &str,
    module: &str,
    references: &References,
) -> Result<Vec<u8>, CompileError> {
    let loaded = libraries::Loaded::default();
    compile(source, module, references, None, &loaded).map(|(object, _)| object)
}

/// Compiles a script that also uses the globals of its design element, if it is
/// in one that has them. `loaded` is what is known from the scripts before it.
fn compile(
    source: &str,
    module: &str,
    references: &References,
    globals: Option<&str>,
    loaded: &libraries::Loaded,
) -> Result<(Vec<u8>, libraries::Libraries), CompileError> {
    let read = lexer::read(source, references.include)?;
    let error = |(place, message): (lexer::Position, String)| read.error(place, &message);
    let mut script =
        parser::Parser::read(&read, module, *references, globals, loaded).map_err(error)?;
    let parts = std::mem::take(&mut script.sections);
    let names = std::mem::take(&mut script.procedure_names);
    let code = codegen::generate(&mut script, &names).map_err(error)?;
    let object = object::write(
        &script.names,
        script.declarations,
        &code,
        script.globals_size,
        &parts,
    )
    .map_err(|_| CompileError::new(source.lines().count(), "the script is too large"))?;
    Ok((object, script.libraries))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Own scripts, and what Notes 14.5 makes of them.
    macro_rules! scripts {
        ($($name:literal),* $(,)?) => {
            [$((
                $name,
                include_str!(concat!("tests/", $name, ".lss")),
                include_bytes!(concat!("tests/", $name, ".bin")) as &[u8],
            )),*]
        };
    }

    const SCRIPTS: [(&str, &str, &[u8]); 64] = scripts![
        "empty",
        "assign",
        "operators",
        "control",
        "procedures",
        "functions",
        "version31",
        "version40",
        "objects",
        "agent_one",
        "agent_two",
        "library_own",
        "library_tools",
        "library_chain",
        "agent_use",
        "agent_other",
        "agent_twice",
        "constants",
        "agent_include",
        "errors",
        "items",
        "client",
        "library_failing",
        "agent_failing",
        "results",
        "library_windows",
        "agent_windows",
        "converted",
        "library_collections",
        "agent_collections",
        "classes",
        "library_animals",
        "library_shelter",
        "agent_shelter",
        "formulas",
        "library_base",
        "library_left",
        "library_right",
        "library_top",
        "agent_top",
        "library_reports",
        "agent_reports",
        "related",
        "library_boxes",
        "agent_boxes",
        "compared",
        "changes",
        "library_outside",
        "agent_outside",
        "agent_colons",
        "agent_method_results",
        "files",
        "others",
        "library_drawing",
        "agent_java",
        "agent_java_library",
        "agent_java_session",
        "agent_properties",
        "library_settings",
        "agent_settings",
        "agent_hidden_names",
        "agent_calendar",
        "agent_letters",
        "agent_names_of_results",
    ];
    /// Its procedures have variables that this compiler does not know itself.
    const OTHER: &[u8] = include_bytes!("tests/library_other.bin");

    fn module(name: &str) -> String {
        match name.strip_prefix("library_") {
            Some(library) => library.to_uppercase(),
            None => AGENT_MODULE.to_string(),
        }
    }

    fn compile(statements: &str) -> Result<Vec<u8>, CompileError> {
        compile_script(
            &format!("Sub Initialize\n{statements}\nEnd Sub"),
            AGENT_MODULE,
            &References::NONE,
        )
    }

    /// The compiled libraries among the scripts.
    fn library(name: &str) -> Option<Vec<u8>> {
        if name == "Other" {
            return Some(OTHER.to_vec());
        }
        let name = format!("library_{}", name.to_lowercase());
        let found = SCRIPTS.iter().find(|(n, ..)| *n == name);
        found.map(|(.., object)| object.to_vec())
    }

    fn formula(text: &str) -> Result<Vec<u8>, String> {
        let us = nsf_core::Locale::us();
        let now = nsf_core::Timedate {
            inner_0: 6_000_000,
            inner_1: 2_470_000,
        };
        let formula = nsf_core::Formula::parse(text, &us).map_err(|e| e.to_string())?;
        formula.compile(&us, now).map_err(|e| e.to_string())
    }

    /// Own files for `%INCLUDE`.
    fn include(name: &str) -> Option<String> {
        let text = match name.strip_prefix("include\\")? {
            "numbers.lss" => include_str!("tests/include/numbers.lss"),
            "texts.lss" => include_str!("tests/include/texts.lss"),
            "statements.lss" => include_str!("tests/include/statements.lss"),
            "more.lss" => include_str!("tests/include/more.lss"),
            _ => return None,
        };
        Some(text.to_string())
    }

    const REFERENCES: References<'static> = References {
        library: &library,
        java: &|name| matches!(name, "Shapes" | "JBox"),
        include: &include,
        formula: &formula,
    };

    /// FNV-1a, for objects that are too large for a file in the repository.
    fn hash(bytes: &[u8]) -> u64 {
        bytes.iter().fold(0xCBF2_9CE4_8422_2325, |hash, &byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01B3)
        })
    }

    /// The names of this library need more than one block.
    #[test]
    fn makes_large_objects() {
        const MARK: &str = "'++LotusScript Development Environment:2:";
        let constants: String = (0..500)
            .map(|i| {
                let text = "long text ".repeat(5 + i % 7);
                format!("Public Const NAME_{i} = \"{text} {i}\"\n")
            })
            .collect();
        let source = format!(
            "{MARK}5:(Options):0:66\nOption Public\n{MARK}5:(Forward):0:1\n\
             Declare Function Last(n As Integer) As String\n\n\
             {MARK}5:(Declarations):0:2\n{constants}{MARK}1:Last:1:8\n\
             Function Last(n As Integer) As String\nLast = NAME_499 & n & \"x\"\nEnd Function"
        );
        let large = compile_script(&source, "BIG", &References::NONE).unwrap();
        assert_eq!(
            (large.len(), hash(&large)),
            (117_694, 0x471B_9982_90B1_C11A)
        );

        let source = format!(
            "{MARK}5:(Options):0:66\nUse \"Big\"\n{MARK}5:(Forward):0:1\n\
             Declare Sub Initialize\n\n{MARK}5:(Declarations):0:2\n\n\
             {MARK}2:Initialize:1:2\nSub Initialize\n\
             Print Last(1); NAME_0; NAME_498\nEnd Sub"
        );
        let references = References {
            library: &|_| Some(large.clone()),
            ..References::NONE
        };
        let agent = compile_script(&source, AGENT_MODULE, &references).unwrap();
        assert_eq!((agent.len(), hash(&agent)), (1_416, 0x6D79_9CF6_D936_27CC));
    }

    #[test]
    fn names_the_line_of_included_files() {
        let compile = |source: &str, text: &str| {
            let references = References {
                include: &|name| match name {
                    "outer" => Some("\n%INCLUDE \"inner\"\n".to_string()),
                    "inner" => Some(text.to_string()),
                    "endless" => Some("%INCLUDE \"endless\"".to_string()),
                    _ => None,
                },
                ..REFERENCES
            };
            compile_script(source, AGENT_MODULE, &references).map_err(|e| e.to_string())
        };
        let outer = "Option Declare\n%INCLUDE \"outer\"";
        assert!(compile(outer, "Const A = 1").is_ok());
        for (source, text, error) in [
            (
                outer,
                "Const A = 1\nConst A = 2",
                "line 2: inner, line 2: A is",
            ),
            (
                outer,
                "Sub b\n\nx = 1\nEnd Sub",
                "line 2: inner, line 3: X is",
            ),
            // The code is made later than everything else.
            (
                "Sub a\n%INCLUDE \"inner\"\nEnd Sub",
                "x = 1\nx = 1.5 & \"a\"",
                "line 2: inner, line 2: this constant",
            ),
            (outer, "%REM", "line 2: inner, line 1: %REM has no end"),
            (outer, "Const A = _", "line 2: inner, line 1: the last line"),
            (
                outer,
                "%Rem2 x",
                "line 2: inner, line 1: the directive %REM2",
            ),
            ("\n%INCLUDE \"c.lss\"", "", "line 2: the file \"c.lss\""),
            ("%INCLUDE inner", "", "line 1: the name of the file"),
            ("%INCLUDE \"inner\" x", "", "line 1: the end of this line"),
            (
                "%INCLUDE \"endless\"",
                "",
                "line 1: endless, line 1: too many",
            ),
        ] {
            let found = compile(source, text).expect_err(source);
            assert!(found.starts_with(error), "{source}, {text}: {found}");
        }
        assert!(compile("%include |inner| 'why", "Const A = 1\r\n\u{1A}").is_ok());
        // All statements of an included file are in the line of `%INCLUDE`.
        let divided = compile("%INCLUDE \"inner\"", "Dim a: Dim b\nDim c:").unwrap();
        assert_eq!(
            divided,
            compile("%INCLUDE \"inner\"", "Dim a\nDim b\nDim c").unwrap()
        );
    }

    #[test]
    fn refuses_names_that_libraries_have() {
        for (source, message) in [
            ("Use \"Tools\"\nPublic counter As Integer", "COUNTER"),
            ("Public counter As Integer\nUse \"Tools\"", "COUNTER"),
            ("Use \"Tools\"\nPublic Sub Count\nEnd Sub", "COUNT"),
            ("Use \" Tools\"", "spaces"),
        ] {
            let error = compile_script(source, AGENT_MODULE, &REFERENCES).expect_err(source);
            assert!(error.message.contains(message), "{source}: {error}");
        }
        for source in [
            "Use \"Tools\"\nDim counter As Integer",
            "Use \"Tools\"\nUse \"TOOLS\"",
            "Use \"Tools\"\nSub a\nDim counter As Integer\ncounter = 1\nEnd Sub",
        ] {
            assert!(
                compile_script(source, AGENT_MODULE, &REFERENCES).is_ok(),
                "{source}"
            );
        }
    }

    #[test]
    fn makes_the_same_as_notes() {
        for (name, source, expected) in SCRIPTS {
            let object = compile_script(source, &module(name), &REFERENCES)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            let first = object.iter().zip(expected).position(|(a, b)| a != b);
            assert_eq!(first, None, "{name} differs");
            assert_eq!(object.len(), expected.len(), "{name}");
            // Line ends of another kind make no difference.
            let windows = source.replace("\r\n", "\n").replace('\n', "\r\n");
            assert_eq!(
                compile_script(&windows, &module(name), &REFERENCES).as_deref(),
                Ok(expected)
            );
        }
    }

    macro_rules! elements {
        ($($part:expr, $name:literal;)*) => {
            &[$((
                $part,
                concat!("element_", $name),
                include_str!(concat!("tests/element_", $name, ".lss")),
                include_bytes!(concat!("tests/element_", $name, ".bin")) as &[u8],
            )),*]
        };
    }

    /// The scripts of an element, in the order of Notes.
    type Element = &'static [(
        ElementPart<'static>,
        &'static str,
        &'static str,
        &'static [u8],
    )];
    const FORM: Element = elements![
        ElementPart::Globals, "order_globals";
        ElementPart::Form, "order_form";
        ElementPart::Action, "order_action";
        ElementPart::Action, "order_action_two";
        ElementPart::Field("a"), "order_field_a";
        ElementPart::Field("b"), "order_field_b";
        ElementPart::Button, "order_button";
    ];
    const VIEW: Element = elements![
        ElementPart::Globals, "orders_globals";
        ElementPart::View, "orders_view";
        ElementPart::Action, "orders_action";
    ];
    /// The button uses a library that another one has used after the form.
    const LINKED: Element = elements![
        ElementPart::Globals, "linked_globals";
        ElementPart::Form, "linked_form";
        ElementPart::Button, "linked_button";
    ];
    /// Only the first script that needs the classes for Java names their extension.
    const JAVA: Element = elements![
        ElementPart::Form, "java_form";
        ElementPart::Action, "java_action";
        ElementPart::Action, "java_action_two";
    ];
    const DATABASE: Element = elements![ElementPart::Database, "db_db";];

    /// The titles of the elements, and their scripts.
    const ELEMENTS: [(&str, Element); 5] = [
        ("Order of today", FORM),
        ("Orders|Alle", VIEW),
        ("Linked", LINKED),
        ("db", DATABASE),
        ("W2", JAVA),
    ];

    /// A script that is in none of the lists above would never be compared.
    #[test]
    fn compares_all_scripts() {
        let scripts = SCRIPTS.iter().map(|(name, ..)| *name);
        let elements = ELEMENTS.iter().flat_map(|(_, scripts)| *scripts);
        let mut listed: Vec<_> = scripts.chain(elements.map(|(_, name, ..)| *name)).collect();
        listed.sort_unstable();
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/src/script_compiler/tests");
        let mut found: Vec<String> = std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "lss"))
            .map(|path| path.file_stem().unwrap().to_str().unwrap().to_string())
            .collect();
        found.sort_unstable();
        assert_eq!(found, listed);
    }

    #[test]
    fn makes_the_scripts_of_elements() {
        for (title, scripts) in ELEMENTS {
            let mut compiler = ElementCompiler::new(title, REFERENCES);
            for (number, (part, _, source, expected)) in scripts.iter().enumerate() {
                let object = compiler
                    .compile(*part, source)
                    .unwrap_or_else(|e| panic!("{title}, {part:?}: {e}"));
                let first = object.iter().zip(*expected).position(|(a, b)| a != b);
                assert_eq!(first, None, "{title}, script {number}, {part:?}");
                assert_eq!(object.len(), expected.len(), "{title}, {part:?}");
            }
        }
    }

    #[test]
    fn hides_the_private_names_of_globals() {
        let mut compiler = ElementCompiler::new("Order", References::NONE);
        let globals = "Dim own As Integer\nPublic total As Integer";
        compiler.compile(ElementPart::Globals, globals).unwrap();
        let mut form = |line: &str| {
            let source = format!("Option Declare\nSub Initialize\n{line}\nEnd Sub");
            compiler.compile(ElementPart::Form, &source)
        };
        assert!(form("Print total").is_ok());
        assert!(form("Print own").is_err());
    }

    #[test]
    fn leaves_out_parts_for_other_systems() {
        const WANTED: &str = "Print 1";
        let wanted = compile(WANTED).unwrap();
        let lines = |source: &str| {
            // The numbers of the lines are in the code.
            let empty = source.split('\n').map(|line| match line == WANTED {
                true => WANTED,
                false => "",
            });
            compile(&empty.collect::<Vec<_>>().join("\n")).unwrap()
        };
        assert_eq!(lines(WANTED), wanted);
        for source in [
            "%If WIN32\nPrint 1\n%Else\nno code\n%End If",
            "%if Windows 'here\nPrint 1\n%elseif WIN32\nno code\n%end if",
            "%If MAC\nno code\n%ElseIf WIN32\nPrint 1\n%Else\nno code\n%End If",
            "%If WIN64\nPrint |\n%Else\nPrint 1\n%End If",
            "%If UNIX\n%REM\n%Include \"none\"\n%End If\nPrint 1",
        ] {
            assert_eq!(compile(source), Ok(lines(source)), "{source}");
        }
        for source in [
            "%If WIN32\nPrint 1",
            "%If WIN32\n%EndIf",
            "%If WIN32\n%If MAC\n%End If\n%End If",
            "%If WIN32\n%Else\n%Else\n%End If",
            "%If WIN32 Or MAC\n%End If",
            "%If\n%End If",
            "%End If",
        ] {
            assert!(compile(source).is_err(), "{source}");
        }
    }

    #[test]
    fn knows_the_upper_case_of_names() {
        let make = |name: &str| {
            let source = format!("Dim größe As Integer\n{name} = 1");
            compile(&format!("{source}\nPrint größe"))
        };
        assert_eq!(make("GRÖßE"), make("größe"));
        // `ß` stays, so this is another variable.
        assert_ne!(make("GRÖSSE"), make("größe"));
        // It is not known what Notes does with others.
        assert!(compile("Dim 名 As Integer").is_err());
    }

    #[test]
    fn checks_the_procedures_of_events() {
        let handle = |handler: &str, statement: &str| {
            let source = format!(
                "Dim timer1 As NotesTimer\nDim other\n{handler}\nEnd {}\n\
                 Sub Initialize\n{statement}\nEnd Sub",
                handler.split(' ').next().unwrap_or_default()
            );
            compile_script(&source, AGENT_MODULE, &References::NONE)
        };
        const WAKE: &str = "Sub Wake(Source As NotesTimer)";
        const CALL: &str = "On Event Alarm From timer1 Call Wake";
        assert!(handle(WAKE, CALL).is_ok());
        for (handler, statement) in [
            ("Sub Wake", CALL),
            ("Sub Wake(Source As NotesDocument)", CALL),
            ("Sub Wake(Source As NotesTimer, a)", CALL),
            ("Function Wake(Source As NotesTimer)", CALL),
            (WAKE, "On Event Alarm From timer1 Call Sleep1"),
            (WAKE, "On Event Click From timer1 Call Wake"),
            (WAKE, "On Event Alarm From other Call Wake"),
            (WAKE, "Set timer1 = Bind(1.5)"),
        ] {
            assert!(
                handle(handler, statement).is_err(),
                "{handler}, {statement}"
            );
        }
        // Notes makes code that takes the member for the procedure.
        let member = "Class a\nt As NotesTimer\nSub b\nOn Event Alarm From Me.t Call Wake\n\
                      End Sub\nEnd Class\nSub Wake(Source As NotesTimer)\nEnd Sub";
        assert!(compile_script(member, AGENT_MODULE, &References::NONE).is_err());
    }

    #[test]
    fn refuses_damaged_libraries() {
        let without = script("agent_use", &References::NONE).unwrap_err();
        assert!(without.message.contains("Chain"), "{without}");
        for (agent, name, step) in [
            ("agent_use", "Tools", 1),
            ("library_shelter", "Animals", 1),
            ("agent_shelter", "Shelter", 1),
            // A large one, so not each of its bytes.
            ("agent_reports", "Reports", 11),
        ] {
            damage(agent, name, step);
        }
    }

    fn script(name: &str, references: &References) -> Result<Vec<u8>, CompileError> {
        let (_, source, _) = SCRIPTS.into_iter().find(|s| s.0 == name).unwrap();
        compile_script(source, &module(name), references)
    }

    /// Compiles a script with a library whose bytes are damaged. They come from
    /// a database, so nothing about them is certain.
    fn damage(agent: &str, damaged_name: &str, step: usize) {
        let tools = library(damaged_name).unwrap();
        for at in (0..tools.len()).step_by(step) {
            let mut damaged = tools.clone();
            damaged[at] ^= 0xFF;
            let find = |damaged: &[u8]| {
                let references = References {
                    library: &|name| match name.eq_ignore_ascii_case(damaged_name) {
                        true => Some(damaged.to_vec()),
                        false => library(name),
                    },
                    ..References::NONE
                };
                let _ = script(agent, &references);
            };
            find(&damaged);
            if at % 7 == 0 {
                find(&tools[..at]);
            }
        }
    }

    #[test]
    fn refuses_what_is_not_known() {
        for (statements, message) in [
            ("Dim a(5) As Integer\nx = a(1, 2)", "number of dimensions"),
            (
                "Dim a() As Integer\nReDim a(1)\nReDim a(1, 2)",
                "number of dimensions",
            ),
            ("Dim a(5) As Integer\nReDim a(6)", "bounds of A"),
            ("Dim a(5 To 4)", "bounds"),
            ("i = 3\nDim a(i)", "not constant"),
            ("Print True%", "TRUE"),
            ("Set x = Nothing%", "NOTHING"),
            ("Dim a(5) As Integer\nx = a & 1", "whole array"),
            ("Dim a(40000)", "too large for the type"),
            ("Dim a(1)(2)", "the end of this line"),
            ("Dim a() As Integer\nReDim a(1) As Long", "another type"),
            ("Dim a() As Integer\nReDim a(UBound(a()))", "ReDim"),
            ("Dim a List As String\nx = a(1, 2)", "one index"),
            ("Dim a List As String\nx = UBound(a)", "whole array"),
            ("Dim a(5)\nx = IsElement(a(1))", "IsElement"),
            ("x = ListTag(\"inner\")", "a name is missing"),
            ("Dim i As Integer\nErase i", "erased"),
            ("Dim x\nForall v In Split(x)\nEnd Forall", "ForAll"),
            ("x = 1\nForall v In x\nEnd Forall\ny = v", "ForAll"),
            ("Dim v\nx = 1\nForall v In x\nEnd Forall", "something else"),
            (
                "Dim a() As Long, x\nForall v In x\nEnd Forall\nForall v In a\nEnd Forall",
                "another type",
            ),
            ("Exit Forall", "no loop here"),
            ("%REM\n%REM\n%END REM", "in another one"),
            ("Names = 1", "NAMES is a constant"),
            ("x = Names\nDim names", "before its declaration"),
            (
                "Dim x As NotesRichTextItem\nCall x.AppendWords(1)",
                "APPENDWORDS",
            ),
            ("Dim doc As NotesUIDocument\nx = doc.Subject", "SUBJECT"),
            ("Dim doc As New NotesUIDocument", "NOTESUIDOCUMENT"),
            ("Dim doc As NotesDocument\nx = doc.Send", "SEND"),
            ("Dim doc As NotesDocument\ndoc.Subject()", "not expected"),
            ("Dim i As Integer\ni.Count = 1", "no members"),
            ("Dim doc As NotesDocument\nx = doc.Encrypt", "ENCRYPT"),
            ("Dim db As NotesDatabase\nx = db.Titel", "TITEL"),
            ("Dim db As NotesDatabase\nx = db", "an object"),
            (
                "Dim db As NotesDatabase\nDim d As NotesDocument\nSet d = db",
                "not for this object",
            ),
            ("On Error Goto failed", "FAILED"),
            (
                "x = Other().Subject\nEnd Sub\nSub Other",
                "OTHER has no value",
            ),
            (
                "x = Other.Subject\nEnd Sub\nFunction Other As Integer",
                "no members",
            ),
            ("On Error 70000 Resume Next", "number of the error"),
            ("again:\nagain:", "AGAIN"),
            ("Goto again", "AGAIN"),
            ("If x Then : y = 2\nEnd If", "the statement END"),
            (
                "Select Case 1\nCase 1: again: x = 1\nEnd Select",
                "behind Case",
            ),
            ("Dim v\nv .count = 1", "only valid here in With"),
            ("Dim i As Integer\nMid(i, 1) = \"inner\"", "cannot be changed"),
            ("Mid(\"abc\", 1) = \"inner\"", "a name is missing"),
            ("With 5\nEnd With", "With needs an object"),
            ("Dim d As NotesDocument\nWith d\nx = 1", "the statement END"),
            ("x = .Subject", "only valid here in With"),
            ("Open \"inner\" For Input", "AS is missing"),
            ("Write #1,", "a value is missing"),
            ("Dim t As String\nFor t = 1 To 2\nNext", "cannot count"),
            ("Dim t As String * 0", "length of the string"),
            (
                "Dim a(1) As String * 2, b(1) As String * 3\nForall v In a\nEnd Forall\nForall v In b\nEnd Forall",
                "another type",
            ),
            ("Static a As Integer\nEnd Sub\nPrivate Static Sub b", "STATIC"),
            // There is no compiler for formulas here.
            ("x = Evaluate(\"@Now\")", "no compiler for formulas"),
            ("Evaluate", "a value is missing"),
            ("Execute", "a value is missing"),
            ("Dim d As NotesDocument\nSet d = Evaluate(d.a(0))", "object"),
            ("If 1 Then Print {a\nb}", "one line"),
            ("Print {a\nb", "the text has no end"),
            ("Dim d As NotesDocument\nPrint d.HasItem(\"inner\")(0)", "index"),
            ("x = 1.5 & \"inner\"", "string"),
            ("x = -&H8000", "too large"),
            ("Const A = -&H8000", "too large"),
            ("If x Then", "the statement END"),
            ("Select Case 1\nDim a\nCase 1\nEnd Select", "first Case"),
        ] {
            let error = compile(statements).expect_err(statements);
            assert!(error.message.contains(message), "{statements}: {error}");
        }
        // A `:` between statements does not count as a line.
        for (statements, line) in [
            ("x = 1\n\nx = 1.5 & \"inner\"", 4),
            ("x = 1: y = 2\nx = 3: y = 4\nx = 1.5 & \"inner\"", 4),
            ("x = 1: x = 1.5 & \"inner\": y = 2", 2),
        ] {
            let error = compile(statements).expect_err(statements);
            assert_eq!(error.line, line, "{statements}");
        }
        for source in [
            "%INCLUDE \"inner\"",
            "Dim a()\nOption Base 1",
            "Option Base 2",
            "Declare Static Function A Lib \"own\" As Long",
            "Declare Private Static Sub Initialize",
            "Private Declare Function A Lib \"own\" As Long",
            "Declare Function A Lib \"own\" (b List As Long) As Long",
            "Public names",
            "Option Compare Loud",
            "Option Declare\nSub a\nx = unheard\nEnd Sub",
            "Public Declare Class A\nClass A\nEnd Class",
            "Class A\nSub b\nx = c\nEnd Sub\nPublic c As Long\nEnd Class",
            "Sub a(b(3))\nEnd Sub",
            "Sub a(ByVal b())\nEnd Sub",
            "Sub a(b() As Long)\nEnd Sub\nSub c(d List As Long)\nCall a(d)\nEnd Sub",
        ] {
            assert!(
                compile_script(source, AGENT_MODULE, &References::NONE).is_err(),
                "{source}"
            );
        }
    }

    #[test]
    fn finds_the_classes_of_libraries() {
        let using = |line: &str| {
            format!("Use \"Animals\"\nSub Initialize\nDim a As Animal, v\n{line}\nEnd Sub")
        };
        for (source, message) in [
            (using("a.legs = 1"), "LEGS"),
            (using("a.tail = 1"), "TAIL"),
            (using("Set a = New Animal"), "number of parameters"),
            (using("x = a.weights(1, 2)"), "number of dimensions"),
            ("Dim a As Animal\nUse \"Animals\"".into(), "ANIMAL"),
            (
                "Use \"Animals\"\nPublic Class Animal\nEnd Class".into(),
                "ANIMAL",
            ),
            (
                "Public Type Size\na As Long\nEnd Type\nUse \"Animals\"".into(),
                "SIZE",
            ),
            (
                "Use \"Animals\"\nClass Cat As Animal\nEnd Class".into(),
                "Sub New",
            ),
        ] {
            let error = compile_script(&source, AGENT_MODULE, &REFERENCES).expect_err(&source);
            assert!(error.message.contains(message), "{source}: {error}");
        }
        for source in [
            "Use \"Animals\"\nPrivate Class Animal\nEnd Class",
            "Use \"Animals\"\nPublic Class Copy\nEnd Class",
        ] {
            let result = compile_script(source, AGENT_MODULE, &REFERENCES);
            assert!(result.is_ok(), "{source}");
        }
    }

    #[test]
    fn refuses_objects_of_other_classes() {
        let declared = "Dim rich As NotesRichTextItem, item As NotesItem, logger As NotesLog\n\
            Dim stamp As NotesDateTime, db As NotesDatabase";
        for (line, message) in [
            ("Call rich.AppendRTItem(logger)", "this argument"),
            ("Call db.GetModifiedDocuments(rich)", "this argument"),
            ("Call rich.AppendRTItem((item))", "this argument"),
            ("Call rich.AppendRTItem()", "an argument is missing"),
            ("Call item.AppendRTItem(item)", "APPENDRTITEM"),
            ("Set logger = rich", "not for this object"),
            ("Call logger.Unheard", "UNHEARD"),
        ] {
            let e = compile(&format!("{declared}\n{line}")).expect_err(line);
            assert!(e.message.contains(message), "{line}: {e}");
        }
        for line in [
            "Call rich.AppendRTItem(item)",
            "Set rich = item",
            "Call db.GetModifiedDocuments()",
        ] {
            compile(&format!("{declared}\n{line}")).expect(line);
        }
    }

    #[test]
    fn refuses_other_extensions_and_wrong_calls_of_java() {
        let script = |options: &str, line: &str| {
            let source = format!("{options}\nSub Initialize\n{line}\nEnd Sub");
            compile_script(&source, AGENT_MODULE, &REFERENCES)
        };
        const JAVA: &str = "UseLSX \"*javacon\"";
        const SESSION: &str = "Dim s As New JavaSession";
        for options in [JAVA, "UseLSX \"*JavaCon\"", "Use \"Shapes\""] {
            script(options, SESSION).expect(options);
        }
        for (options, line, message) in [
            ("", SESSION, "JAVASESSION"),
            ("UseLSX \"*other\"", "", "extension"),
            ("UseLSX \"njavacon\"", SESSION, "extension"),
            (
                "Const NAME = \"*javacon\"\nUseLSX NAME",
                SESSION,
                "NAME is not a valid name",
            ),
            ("Dim s As JavaSession\nUse \"Shapes\"", "", "JAVASESSION"),
            ("Use \"Shape\"", "", "Shape"),
            (JAVA, "Dim c As New JavaClass", "JAVACLASS"),
            (JAVA, "Dim s As JavaSession\nCall s.Unheard()", "UNHEARD"),
            (JAVA, "Dim s As JavaSession\nCall s.GetClass()", "argument"),
            (JAVA, "Dim o As JavaObject\nPrint o", "object"),
            (
                JAVA,
                "Dim o As JavaObject\nPrint o(1)",
                "O cannot be called",
            ),
        ] {
            let error = script(options, line).expect_err(options);
            assert!(
                error.message.contains(message),
                "{options}, {line}: {error}"
            );
        }
        // Without them, the names are free.
        let own = "Class JavaSession\nEnd Class";
        script(own, SESSION).unwrap();
    }

    #[test]
    fn refuses_wrong_objects_of_properties() {
        let set = |line: &str| {
            let source = format!(
                "Class Holder\nd As NotesDocument\nProperty Get P(i As Integer) As NotesDocument\n\
                 Set P = d\nEnd Property\nProperty Set P(i As Integer) As NotesDocument\n\
                 Set d = P\nEnd Property\nEnd Class\nSub Initialize\nDim h As New Holder, \
                 d As NotesDocument, item As NotesItem, db As NotesDatabase\n{line}\nEnd Sub"
            );
            compile_script(&source, AGENT_MODULE, &REFERENCES)
        };
        set("Set h.P(1) = d").unwrap();
        for line in [
            "Set h.P(1) = item",
            "Set h.P(1) = (d)",
            "Set h.P(1) = 5",
            "h.P(1) = d",
            // Notes forgets the 1.
            "Set h.P(1) = New NotesDocument(db)",
        ] {
            set(line).expect_err(line);
        }
    }

    #[test]
    fn refuses_what_is_wrong_in_properties_of_the_script() {
        let get = "Property Get P As Integer\nEnd Property\n";
        let set = "Property Set P As Integer\nEnd Property\n";
        let object = "Property Get P As NotesDocument\nEnd Property\n";
        let using = |line: &str| format!("Dim v\nSub Initialize\n{line}\nEnd Sub\n");
        let compile = |source: String| compile_script(&source, AGENT_MODULE, &REFERENCES);
        for source in [
            format!("{get}{set}{}", using("P = P + 1")),
            format!("{}{get}{set}", using("P = P() + 1")),
            format!("{object}{}", using("Call P.Save(1, 0)")),
            // A name of the procedure hides the property.
            format!("{get}{}", using("Dim P As String\nP = \"a\"")),
        ] {
            compile(source.clone()).unwrap_or_else(|error| panic!("{error}: {source}"));
        }
        for (source, message) in [
            (format!("{get}{}", using("P = 1")), "P"),
            (format!("{set}{}", using("Print P")), "P"),
            (format!("{get}{}", using("Call P")), "P"),
            (format!("{get}{}", using("Print P(1)")), "P"),
            (format!("{get}{get}"), "P"),
            (format!("{get}Property Set P As Long\nEnd Property"), "P"),
            (format!("{get}Sub P\nEnd Sub"), "P"),
            (
                "Property Get P\nExit Function\nEnd Property".to_string(),
                "Exit",
            ),
            // Notes looks for the member in the wrong place.
            (
                format!("{}{object}", using("Call P.Save(1, 0)")),
                "must stand in front",
            ),
        ] {
            let error = compile(source.clone()).expect_err(&source);
            assert!(error.message.contains(message), "{source}: {error}");
        }
    }

    #[test]
    fn refuses_names_of_procedures_that_are_hidden_too_late() {
        let compile = |lines: &str| {
            let source = format!("Sub Rules\nEnd Sub\nSub Initialize\n{lines}\nEnd Sub");
            compile_script(&source, AGENT_MODULE, &REFERENCES)
        };
        compile("Dim Rules As Integer\nRules = 1").unwrap();
        compile("Call Rules").unwrap();
        compile("Call Rules\nDim Rules As Integer").unwrap_err();
        compile("Dim Rules As Integer\nCall Rules").unwrap_err();
    }

    #[test]
    fn refuses_texts_that_depend_on_windows() {
        for right in ["True", "1 = 2", "2.0", "3@", "-4", "99999"] {
            compile(&format!("Dim t As String\nt = {right}")).expect(right);
        }
        for wrong in ["1.5", "0.5@", "1E20", "1.5 * 3"] {
            compile(&format!("Dim t As String\nt = {wrong}")).expect_err(wrong);
        }
    }

    #[test]
    fn refuses_results_that_are_not_known() {
        for right in [
            "Sin(0)",
            "Exp(1)",
            "Log(3)",
            "2 ^ 0.5",
            "Round(2.5, 0)",
            "Val(\"1.5\")",
            "TimeNumber(1, 2, 3)",
            "1 + \"&HFF\"",
            "Len(\"ab\") + \"4\"",
        ] {
            compile(&format!("Dim v\nv = {right}")).expect(right);
        }
        for wrong in [
            "Sin(1)",
            "Exp(2)",
            "Atn2(1, 2)",
            "1.5@ + 1",
            "\"a\" Like \"b\"",
            "Int(1.5@)",
            "1 + \"1.5\"",
            "Len(\"ab\") = \"x\"",
            "UCase(\"4\") = True",
            "CStr(1) & 1.5",
        ] {
            compile(&format!("Dim v\nv = {wrong}")).expect_err(wrong);
        }
    }

    #[test]
    fn refuses_wrong_default_types() {
        let with = |lines: &str| {
            let source = format!("{lines}\nSub Initialize\nEnd Sub");
            compile_script(&source, AGENT_MODULE, &References::NONE)
        };
        with("Option Public\nDefInt A-C, X\nDefStr D").unwrap();
        for (wrong, message) in [
            ("DefInt A-C\nDefStr B", "only have one type"),
            ("DefInt 1", "a word is missing"),
            ("DefInt AB", "a letter is missing"),
            ("Dim x\nDefInt A", "DefInt"),
        ] {
            let error = with(wrong).expect_err(wrong).message;
            let (error, message) = (error.to_uppercase(), message.to_uppercase());
            assert!(error.contains(&message), "{wrong}: {error}");
        }
    }

    #[test]
    fn refuses_wrong_statements_in_one_line() {
        for right in [
            "For a = 1 To 2\nFor b = 1 To 2\nNext b, a",
            "If a Then For b = 1 To 2: Print b: Next Else Print 1",
            "If a Then Dim c As Integer: c = 1",
            "End 3",
            "b = v IsA \"Other\"",
        ] {
            compile(&format!("Dim a, b, v\n{right}")).expect(right);
        }
        for wrong in [
            "For a = 1 To 2\nFor b = 1 To 2\nNext a, b",
            "For a = 1 To 2\nNext a, b",
            "If a Then For b = 1 To 2: Print b",
            "If a Then Print 1: Next",
            "b = 1 IsA \"Other\"",
            "b = v IsA",
            "a = 1 Rem text",
            "_c = 1",
            "End \"a\", 1",
        ] {
            compile(&format!("Dim a, b, v\n{wrong}")).expect_err(wrong);
        }
    }

    #[test]
    fn refuses_values_for_procedures() {
        let with = |line: &str| {
            let source = format!("Sub Run(a)\nEnd Sub\nSub Initialize\n{line}\nEnd Sub");
            compile_script(&source, AGENT_MODULE, &References::NONE)
        };
        for right in ["Run (1)", "Run (1) + 2", "Run (1) < 2", "Run ((1) = 2)"] {
            with(right).expect(right);
        }
        for wrong in ["Run(1) = 2", "Run (1) = 2", "CreateObject(1) = 2"] {
            let error = with(wrong).expect_err(wrong).message;
            assert!(error.contains("cannot be set"), "{wrong}: {error}");
        }
    }

    #[test]
    fn sets_variants_to_converted_values() {
        let with = |line: &str| {
            compile(&format!(
                "Dim v, w, t As String, d As NotesDocument\n{line}"
            ))
        };
        with("Set v = CVar(t)").unwrap();
        with("Set v = CVar(w)").unwrap();
        for wrong in ["Set v = CVar(d)", "Set d = CVar(w)", "Set v = CStr(w)"] {
            with(wrong).expect_err(wrong);
        }
    }

    #[test]
    fn refuses_what_is_wrong_in_classes() {
        let animal = "Class Animal\nPrivate legs As Integer\nPublic other As Animal\n\
            Sub New(legs As Integer)\nEnd Sub\nProperty Get Size As Integer\nEnd Property\n\
            Sub Run(far As Integer)\nEnd Sub\nEnd Class\n";
        let using =
            |line: &str| format!("{animal}Sub Initialize\nDim a As Animal, v\n{line}\nEnd Sub");
        let derived = |body: &str| format!("{animal}Class Dog As Animal\n{body}\nEnd Class");
        let own = |body: &str| format!("Class a\n{body}\nEnd Class");
        for (source, message) in [
            (using("a.legs = 1"), "LEGS"),
            (using("a.Size = 1"), "SIZE"),
            (using("a.tail = 1"), "TAIL"),
            (using("Set a = New Animal"), "number of parameters"),
            (using("a = v"), "an object"),
            (using("x = Me.Size"), "Me is only"),
            (derived("Sub Run(near As String)\nEnd Sub"), "RUN"),
            (derived("Public legs As Integer"), "LEGS"),
            (derived("Sub Jump\nAnimal..legs = 1\nEnd Sub"), "no method"),
            (own("Dim b As Integer"), "AS is missing"),
            (own("Private Sub New\nEnd Sub"), "NEW"),
            (own("Sub b\nx = Me.c\nEnd Sub"), "C"),
            (own("Sub b\nEnd Sub\nSub b\nEnd Sub"), "B"),
            (own("Class b\nEnd Class"), "AS is missing"),
            (
                own("Function Left As Integer\nLeft = 1\nEnd Function"),
                "LEFT",
            ),
            (own("Function Dir As Integer\nDir = 1\nEnd Function"), "DIR"),
            ("Sub Beep\nEnd Sub".into(), "BEEP"),
            ("Sub b(Left As Integer)\nEnd Sub".into(), "LEFT"),
            (
                "Class a\nPublic b() As Integer\nEnd Class\nSub c\nDim d List As a\n\
                    ForAll e In d\nReDim e.b(1)\nEnd ForAll\nEnd Sub"
                    .into(),
                "ForAll element",
            ),
            (
                own("Property Get b As Variant\nx = c.b\nEnd Property\n\
                    Property Get c As a\nEnd Property"),
                "for the result of this function",
            ),
            (own("x = 1"), "AS is missing"),
            ("Class a As a\nEnd Class".into(), "A"),
            (
                "Class a As NotesDocument\nEnd Class".into(),
                "NOTESDOCUMENT",
            ),
            ("Class a".into(), "the end of"),
            ("End Class".into(), "END cannot"),
            (
                "Type a\nb() As Integer\nEnd Type".into(),
                "B is not valid in a Type",
            ),
            (
                "Type a\nb As Integer * 5\nEnd Type".into(),
                "the end of this line",
            ),
            ("Type a\nEnd Type".into(), "A is empty"),
            (
                "Sub b\nDim c As a\nEnd Sub\nType a\nb As Integer\nEnd Type".into(),
                "A",
            ),
        ] {
            let result = compile_script(&source, AGENT_MODULE, &References::NONE);
            let error = result.expect_err(&source);
            assert!(error.message.contains(message), "{source}: {error}");
        }
    }

    #[test]
    fn refuses_what_is_too_large() {
        let nested = |n| format!("x = {}1{}", "(".repeat(n), ")".repeat(n));
        assert!(compile(&nested(10)).is_ok());
        assert!(compile(&nested(100_000)).is_err());
        assert!(compile(&format!("x = {}1", "-".repeat(100_000))).is_err());
        assert!(compile(&format!("x = 1{}", " + 1".repeat(100_000))).is_err());
        assert!(compile(&"If x Then\n".repeat(50_000)).is_err());
        let variables = |n| (0..n).map(|i| format!("v{i} = 1\n")).collect::<String>();
        assert!(compile(&variables(1365)).is_ok());
        assert!(compile(&variables(1366)).is_err());
        assert!(compile(&"x = 1\n".repeat(20_000)).is_err());
        let globals = |n| {
            let lines: String = (0..n).map(|i| format!("Dim v{i}\n")).collect();
            compile_script(&lines, AGENT_MODULE, &References::NONE).map(|object| object.len())
        };
        assert!(globals(2100).is_ok());
        assert!(globals(3000).is_err());
        let constants = |n| {
            let lines: String = (0..n).map(|i| format!("Const v{i} = 5\n")).collect();
            compile_script(&lines, AGENT_MODULE, &References::NONE).map(|object| object.len())
        };
        assert!(constants(2030).is_ok());
        assert!(constants(2100).is_err());

        // A debug build needs more of the stack than a thread for tests has.
        with_large_stack(|| {
            let refuses = |statement: &str| {
                let error = compile(statement).expect_err(&statement[..20]);
                assert_eq!(error.message, "this expression is too long");
            };
            refuses(&all_operators(200));
            // Each part is allowed alone.
            let inner = all_operators(20).replacen("x = ", "", 1);
            assert!(compile(&format!("x = ({inner})")).is_ok());
            refuses(&format!("x = ({inner}) + ({inner})"));
            let powers = "^1".repeat(200);
            let products = "*1".repeat(200);
            assert!(compile(&format!("x = a{powers}{products}")).is_ok());
            refuses(&format!("x = a{powers}{products} Mod 1"));
            assert!(compile(&format!("x = a{}", ".b".repeat(400))).is_ok());
            refuses(&format!("x = a{}", ".b".repeat(401)));
            refuses(&format!("x = a{}", ".b".repeat(100_000)));
            // The next expression begins anew.
            let line = format!("Print a{powers}, b{powers}, c{powers}\n");
            assert!(compile(&line.repeat(2)).is_ok());
        });
    }

    fn with_large_stack(test: impl FnOnce() + Send + 'static) {
        let thread = std::thread::Builder::new().stack_size(64 << 20);
        thread.spawn(test).unwrap().join().unwrap();
    }

    /// Each operator several times, with those first that are calculated first,
    /// so that all are in the left side of the next one.
    fn all_operators(count: usize) -> String {
        const OPERATORS: [&str; 12] = [
            "^1", "*1", "\\1", " Mod 1", "+1", " & 1", "=1", " And 1", " Or 1", " Xor 1", " Eqv 1",
            " Imp 1",
        ];
        let operators = OPERATORS.map(|operator| operator.repeat(count));
        format!("x = a{}", operators.concat())
    }

    /// All this needs some milliseconds, but took minutes or much longer when
    /// each operator was looked at again for all those above it.
    #[test]
    fn compiles_long_expressions_in_time() {
        with_large_stack(|| {
            let start = std::time::Instant::now();
            let variables = all_operators(33);
            let constants = format!("x = 1{}{}", "+1".repeat(200), " & 1".repeat(200));
            for statement in [variables, constants] {
                let lines = format!("{statement}\n").repeat(20);
                assert!(compile(&lines).is_ok(), "{statement}");
            }
            for sign in ["-", "Not "] {
                for value in ["a", "1"] {
                    let statement = format!("x = {}{value}", sign.repeat(36));
                    assert!(compile(&statement).is_ok(), "{statement}");
                }
            }
            let statements = ": If x".repeat(30_000);
            assert!(compile(&format!("x = 1{statements}")).is_err());
            assert!(compile(&format!("x = 1{}", ":".repeat(60_000))).is_ok());
            let seconds = start.elapsed().as_secs();
            assert!(seconds < 10, "{seconds} seconds");
        });
    }

    #[test]
    fn refuses_numbers_that_are_too_large() {
        let digits = "9".repeat(400);
        for number in [
            "1E999", "1E999#", "1E999!", "1E999@", "1E999&", "-1E999", &digits,
        ] {
            let error = compile(&format!("x = {number}")).expect_err(number);
            assert_eq!(error.message, "the number is too large", "{number}");
        }
        assert!(compile("x = 1E308").is_ok());
        assert!(compile(&format!("x = 0.{digits}")).is_ok());
    }

    /// Each statement with its line, where its tokens are in other lines, the
    /// points behind a space, and the tokens.
    #[test]
    fn divides_lines_into_statements() {
        let divide = |source: &str| {
            let read = match lexer::read(source, &|_| None) {
                Ok(read) => read,
                Err(error) => return vec![error.message],
            };
            let show = |line: &lexer::Line| {
                let tokens = line.tokens.iter().enumerate().map(|(index, token)| {
                    let place = line.place_of(index).number;
                    let point = if line.is_apart(index) { " " } else { "" };
                    match token {
                        lexer::Token::Word(word, _) => format!("{place}{word}"),
                        lexer::Token::Text(text) => format!("{place}{text:?}"),
                        lexer::Token::Symbol(symbol) => format!("{place}{point}{symbol}"),
                        lexer::Token::Number(_) => format!("{place}#"),
                    }
                });
                let tokens: Vec<_> = tokens.collect();
                format!("{}| {}", line.place.number, tokens.join(" "))
            };
            read.lines.iter().map(show).collect()
        };
        for (source, statements) in [
            ("If a Then b : c", vec!["1| 1IF 1A 1THEN 1B 1: 1C"]),
            (
                "If a Then b Else c : d",
                vec!["1| 1IF 1A 1THEN 1B 1ELSE 1C 1: 1D"],
            ),
            ("x: y = 1: z = 2", vec!["1| 1X 1: 1Y 1= 1#", "1| 1Z 1= 1#"]),
            ("x:", vec!["1| 1X 1:"]),
            ("x::y", vec!["1| 1X 1:", "1| 1Y"]),
            (":: a : b :", vec!["1| 1A 1: 1B"]),
            (
                "Print \"a:b\": Print {c:d}: Print |e:f|",
                vec![
                    "1| 1PRINT 1\"a:b\"",
                    "1| 1PRINT 1\"c:d\"",
                    "1| 1PRINT 1\"e:f\"",
                ],
            ),
            ("a(1): b(2)", vec!["1| 1A 1( 1# 1)", "1| 1B 1( 1# 1)"]),
            ("If a Then", vec!["1| 1IF 1A 1THEN"]),
            ("If a Then: b", vec!["1| 1IF 1A 1THEN 1: 1B"]),
            ("If a: b", vec!["1| 1IF 1A", "1| 1B"]),
            ("If a: b Then", vec!["1| 1IF 1A", "1| 1B 1THEN"]),
            (
                "If a: If b Then c: d",
                vec!["1| 1IF 1A 1: 1IF 1B 1THEN 1C 1: 1D"],
            ),
            ("Case 1: a: b", vec!["a label cannot stand behind Case"]),
            (
                "Case 1: If a Then b: c",
                vec!["1| 1CASE 1#", "1| 1IF 1A 1THEN 1B", "1| 1C"],
            ),
            (
                "Case 1: If a Then b: Case 2: If c Then d: e",
                vec![
                    "1| 1CASE 1#",
                    "1| 1IF 1A 1THEN 1B",
                    "1| 1CASE 1#",
                    "1| 1IF 1C 1THEN 1D",
                    "1| 1E",
                ],
            ),
            ("Case 1:: again: x", vec!["1| 1CASE 1#", "1| 1AGAIN 1: 1X"]),
            (
                "again: If a Then b: c",
                vec!["1| 1AGAIN 1: 1IF 1A 1THEN 1B 1: 1C"],
            ),
            ("again: Case 1: b", vec!["1| 1AGAIN 1: 1CASE 1#", "1| 1B"]),
            ("again: more: c", vec!["1| 1AGAIN 1: 1MORE", "1| 1C"]),
            ("Beep: x", vec!["1| 1BEEP", "1| 1X"]),
            (
                "a: b _\n: c: _\n .d: e",
                vec!["2| 1A 1: 1B", "3| 2C 2: 3 . 3D", "3| 3E"],
            ),
            (
                "a: _\nb: .c .d: e .f",
                vec!["2| 1A 1: 2B", "2| 2 . 2C 2 . 2D", "2| 2E 2 . 2F"],
            ),
            ("If a Then b _\n: c", vec!["2| 1IF 1A 1THEN 1B 2: 2C"]),
            ("a 'x: y", vec!["1| 1A"]),
            ("a: Rem b: c", vec!["1| 1A 1:"]),
        ] {
            assert_eq!(divide(source), statements, "{source}");
        }
    }

    /// Damaged scripts are errors, or other scripts, but never a panic.
    #[test]
    fn reads_damaged_scripts() {
        let mut random = 1u32;
        let mut next = |limit: usize| {
            random = random.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (random >> 8) as usize % limit
        };
        for (name, source, _) in SCRIPTS {
            let words: Vec<&str> = source.split_inclusive([' ', '\n', '(', ',', '.']).collect();
            for _ in 0..200 {
                let mut words = words.clone();
                for _ in 0..=next(3) {
                    let (from, to) = (next(words.len()), next(words.len()));
                    match next(3) {
                        0 => drop(words.remove(from)),
                        1 => words.insert(to, words[from]),
                        _ => words.swap(from, to),
                    }
                }
                let _ = compile_script(&words.concat(), &module(name), &References::NONE);
            }
        }
    }
}
