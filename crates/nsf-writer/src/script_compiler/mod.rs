//! A compiler for a part of LotusScript that works without Notes.
//!
//! It makes the same bytes as Notes 14.5. Everything that is not known to be
//! the same is an error. The format is described in `docs/format-notes.md`.

mod builtins;
pub(crate) mod classes;
mod codegen;
mod lexer;
mod libraries;
mod object;
mod parser;
mod syntax;
pub(crate) mod types;

/// Why a script cannot be compiled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompileError {
    /// The line of the stored source, from 1.
    pub line: usize,
    pub message: String,
}

impl CompileError {
    fn new(line: usize, message: &str) -> Self {
        Self {
            line,
            message: message.to_string(),
        }
    }
}

impl std::fmt::Display for CompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for CompileError {}

/// The name that Notes gives to the script of an agent.
pub const AGENT_MODULE: &str = "$ASSISTACTION";

/// Compiles the source as it is stored in a design element, with the lines
/// that begin each of its parts. `module` is the name of the script library in
/// upper case, or [`AGENT_MODULE`].
///
/// `library` returns the compiled form of a script library (the item
/// `$ScriptLib_O`), which is needed for `Use`.
pub fn compile_script(
    source: &str,
    module: &str,
    library: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Result<Vec<u8>, CompileError> {
    let (lines, sections) = lexer::read(source)?;
    let mut script = parser::Parser::read(&lines, &sections, module, library)?;
    let parts = std::mem::take(&mut script.sections);
    let names = std::mem::take(&mut script.procedure_names);
    let code = codegen::generate(&mut script, &names)?;
    object::write(
        &script.names,
        script.declarations,
        &code,
        script.globals_size,
        &parts,
    )
    .map_err(|_| CompileError::new(source.lines().count(), "the script is too large"))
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

    const SCRIPTS: [(&str, &str, &[u8]); 16] = scripts![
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
            &|_| None,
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

    #[test]
    fn makes_the_same_as_notes() {
        for (name, source, expected) in SCRIPTS {
            let object = compile_script(source, &module(name), &library)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            let first = object.iter().zip(expected).position(|(a, b)| a != b);
            assert_eq!(first, None, "{name} differs");
            assert_eq!(object.len(), expected.len(), "{name}");
            // Line ends of another kind make no difference.
            let windows = source.replace("\r\n", "\n").replace('\n', "\r\n");
            assert_eq!(
                compile_script(&windows, &module(name), &library).as_deref(),
                Ok(expected)
            );
        }
    }

    #[test]
    fn refuses_damaged_libraries() {
        let (_, source, _) = SCRIPTS.into_iter().find(|s| s.0 == "agent_use").unwrap();
        let without = compile_script(source, AGENT_MODULE, &|_| None).unwrap_err();
        assert!(without.message.contains("Chain"), "{without}");
        // The bytes come from a database, so nothing about them is certain.
        let tools = library("Tools").unwrap();
        for at in 0..tools.len() {
            let mut damaged = tools.clone();
            damaged[at] ^= 0xFF;
            let find = |damaged: &[u8]| {
                let _ = compile_script(source, AGENT_MODULE, &|name| match name
                    .eq_ignore_ascii_case("tools")
                {
                    true => Some(damaged.to_vec()),
                    false => library(name),
                });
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
            ("x = unknown", "UNKNOWN is not known"),
            ("Dim a(5) As Integer", "arrays and lists"),
            ("Dim a List As String", "arrays and lists"),
            ("Dim doc As NotesUIDocument", "NOTESUIDOCUMENT"),
            ("Dim doc As NotesDocument\nx = doc.Encrypt", "ENCRYPT"),
            ("Dim db As NotesDatabase\nx = db.Titel", "TITEL"),
            ("Dim db As NotesDatabase\nx = db", "an object"),
            (
                "Dim db As NotesDatabase\nDim d As NotesDocument\nSet d = db",
                "not for this object",
            ),
            ("On Error Goto failed", "ON"),
            ("again:\nx = 1", "labels"),
            ("Goto again", "GOTO"),
            ("ReDim a(5)", "REDIM"),
            ("x = 1: y = 2", "several statements"),
            ("x = Evaluate(\"@Now\")", "EVALUATE"),
            ("Open \"a\" For Input As 1", "OPEN"),
            ("x = 1.5 & \"a\"", "string"),
            ("Forall v In x\nEnd Forall", "FORALL"),
            ("If x Then", ""),
        ] {
            let error = compile(statements).expect_err(statements);
            assert!(error.message.contains(message), "{statements}: {error}");
        }
        let lines = compile("x = 1\n\nx = y").expect_err("y is not known");
        assert_eq!(lines.line, 4);
        for source in [
            "Type a\nb As Integer\nEnd Type",
            "%INCLUDE \"a\"",
            "Class a\nEnd Class",
        ] {
            assert!(
                compile_script(source, AGENT_MODULE, &|_| None).is_err(),
                "{source}"
            );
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
            compile_script(&lines, AGENT_MODULE, &|_| None).map(|object| object.len())
        };
        assert!(globals(2000).is_ok_and(|size| size < 65_388));
        assert!(globals(2100).is_err());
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
                let _ = compile_script(&words.concat(), &module(name), &|_| None);
            }
        }
    }
}
