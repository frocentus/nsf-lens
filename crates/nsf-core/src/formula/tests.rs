use super::*;
use crate::Timedate;

/// Formulas with the results of Notes 14.5.1 under a German Windows, and for
/// some the compiled form. Many are the tests of the Java formula engine
/// <https://github.com/frocentus/domcouch>.
const NOTES: &str = include_str!("notes.tsv");

fn locale() -> Locale {
    Locale {
        thousands: '\u{A0}',
        ..Locale::german()
    }
}

/// 23 December 2026, 22:42:31 in Central Europe.
fn settings() -> Settings {
    Settings {
        locale: locale(),
        now: Timedate {
            inner_0: 0x0077_3FCF,
            inner_1: 0xC125_8ED6,
        },
        user_name: "CN=Anna Berg/O=Acme".into(),
    }
}

struct Fields;

impl FormulaDocument for Fields {
    fn item(&self, name: &str) -> Option<Value> {
        let texts = |list: &[&str]| Value::Text(list.iter().map(|t| t.to_string()).collect());
        let time = |text: &str| match &Formula::parse(text, &locale()).unwrap().statements[0].kind {
            StatementKind::Main {
                value: Expr::Time(time),
                ..
            } => Value::Time(vec![*time]),
            other => panic!("{other:?}"),
        };
        Some(match name.to_lowercase().as_str() {
            "subject" => texts(&["Hello World"]),
            "categories" => texts(&["A", "B", "C", "D", "E"]),
            "num" => Value::number(4.5),
            "nums" => Value::Number(vec![1.0, 2.0, 3.0]),
            "dt" => time("[1.2.2020 10:30]"),
            "rng" => time("[1.2.2020 - 5.2.2020]"),
            _ => return None,
        })
    }

    fn function(&self, function: Function, arguments: &[Value]) -> Option<Value> {
        (function.name() == Some("DbTitle") && arguments.is_empty()).then(|| Value::text("Books"))
    }
}

fn show(value: &Value) -> String {
    let join = |list: Vec<String>| list.join(" : ");
    // Without the last digits, in which computers may differ.
    let number = |n: &f64| match format!("{n:.11e}").parse::<f64>() {
        Ok(rounded) => format!("{rounded}"),
        Err(_) => n.to_string(),
    };
    let time = |t: &Timedate| t.iso8601().unwrap_or_else(|| t.hex_id());
    match value {
        Value::Text(list) => join(list.iter().map(|t| format!("{t:?}")).collect()),
        Value::Number(list) => join(list.iter().map(number).collect()),
        Value::Time(list) => {
            let entry = |entry: &TimeEntry| match entry {
                TimeEntry::One(t) => format!("[{}]", time(t)),
                TimeEntry::Range(a, b) => format!("[{} - {}]", time(a), time(b)),
            };
            join(list.iter().map(entry).collect())
        }
        // `NSFComputeEvaluate` returns `@Error` as this number.
        Value::Error(FormulaError::ERROR) => "inf".into(),
        Value::Error(error) => format!("error 0x{:04X}", error.0),
        other => format!("{other:?}").to_lowercase(),
    }
}

fn evaluate(source: &str) -> Result<Evaluation, EvaluationError> {
    let formula = Formula::parse(source, &locale()).unwrap_or_else(|e| panic!("{source}: {e}"));
    formula.evaluate(&Fields, &settings())
}

fn result(source: &str) -> String {
    match evaluate(source) {
        Ok(evaluation) => show(&evaluation.value),
        Err(error) => error.to_string(),
    }
}

fn bytes(hex: &str) -> Vec<u8> {
    let pair = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap();
    (0..hex.len()).step_by(2).map(pair).collect()
}

#[test]
fn results_are_those_of_notes() {
    let mut count = 0;
    let mut wrong = Vec::new();
    for line in NOTES.lines() {
        let mut parts = line.split('\t');
        let (source, expected) = (parts.next().unwrap(), parts.next().unwrap());
        let found = result(source);
        count += 1;
        if found != expected {
            wrong.push(format!("{source}\n  Notes: {expected}\n  here:  {found}"));
        }
    }
    assert!(count > 1000);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn compiled_formulas_become_the_source() {
    let mut count = 0;
    for line in NOTES.lines() {
        let mut parts = line.split('\t');
        let (source, compiled) = (parts.next().unwrap(), parts.nth(1));
        let Some(compiled) = compiled else { continue };
        let formula = Formula::from_compiled(&bytes(compiled)).unwrap();
        assert_eq!(formula.source(&locale()), source);
        let parsed = Formula::parse(source, &locale()).unwrap();
        let kinds = |f: Formula| f.statements.into_iter().map(|s| s.kind).collect::<Vec<_>>();
        assert_eq!(kinds(formula), kinds(parsed), "{source}");
        count += 1;
    }
    assert!(count > 200);
}

/// Compiled by Notes 14.5.1 on 25 December 2026.
const COMPILED: &[(&str, &str)] = &[
    (
        "a +  \t \n   b",
        "28000000140005000100610005000100620022020300070012000c00093153325332455452533345",
    ),
    (
        "SELECT Form = \"A\" & !(b | c)",
        "420000002a0005000400466f726d0100010041000a020500010062000500010063001d0204001e011c020300070016001000094c3153325333533453355338533953",
    ),
    (
        "x := 1;\n\nFIELD y := x;\nDEFAULT z := y;\nENVIRONMENT e := \"1\";\nREM {a \\} b};\nREM;\n@If(x = 1; \"ä\"; y; z; [Tomorrow])",
        "100101001400010078000000000000000000f03f030007000c00050009315332530003001000010079000500010078000300070010000a00093052523153325333530200100001007a00050001007900030007001000090009305231533253335300060010000100650001000100310003000700100009000930523153325333530007000c00050061207d20620007000c00050009305231530007000600000007000a0003000930520000004e000500010078000000000000000000f03f0a02af0034000c00010001008400ae002800050001007900af001e000c00050001007a00ae0012000200ffffffffd98e2500ae000400b5050300070018001100093052335334533653385331305331325300",
    ),
    (
        "a;FIELD b:=1;c:=2",
        "580000000c00050001006100030007000c00050009305330450003001400010062000000000000000000f03f030007000a00030009315300010014000100630000000000000000000040030007000c000500093053304500",
    ),
    (
        "x:=y:=1;x[1][2]",
        "5a0001001c00010078000500010079000000000000000000f03f0902030007000c000500093053304500000024000500010078000000000000000000f03f0000000000000000004020022002030007000c000500093053304500",
    ),
    (
        "@If(@IsNotesBrowserPlugin; @Command([FileSave]); @Error)",
        "42000a00040000003000fb008401af00240012000200c60b000000000000ed01ae0012000000000000000000f07fae000400b503030007000c000500093453395300",
    ),
    (
        "Path := 1; Path",
        "3c00010016000400506174680000000000000000f03f030007000c00050009315332530000000e000500040050617468030007000a00030009305300",
    ),
];

/// Compiles a formula at 25 December 2026.
fn compile(source: &str) -> std::result::Result<Vec<u8>, String> {
    let formula = Formula::parse(source, &locale()).map_err(|e| e.to_string())?;
    let now = Timedate::from_iso8601("2026-12-25T12:00:00Z").unwrap();
    let compiled = formula.compile(&locale(), now);
    compiled.map_err(|e| e.to_string())
}

#[test]
fn sources_are_compiled_as_in_notes() {
    let mut count = 0;
    for line in NOTES.lines() {
        let mut parts = line.split('\t');
        let (source, compiled) = (parts.next().unwrap(), parts.nth(1));
        let Some(compiled) = compiled else { continue };
        assert_eq!(compile(source), Ok(bytes(compiled)), "{source}");
        count += 1;
    }
    assert!(count > 600);
    // White space, comments, statements and functions of the second group.
    for (source, compiled) in COMPILED {
        assert_eq!(compile(source), Ok(bytes(compiled)), "{source}");
    }
}

/// What Notes cannot compile is refused.
#[test]
fn wrong_formulas_are_not_compiled() {
    for source in [
        "@If(1;2)",
        "@Subset(a)",
        "@Text",
        "@All(1)",
        "@Middle(a;1;2;3)",
        "@IsNotesBrowserPlugin(1)",
        "a+rem",
        "FIELD select:=1;a",
        "+x:=1",
        "(x:=1)",
        "SELECT a:=1",
        "SELECT a;SELECT b",
        "x:=1;REM {k}",
        "@Command([ FileSave])",
        "[31.2.2020]",
    ] {
        assert!(compile(source).is_err(), "{source}");
    }
    let long = format!("\"{}\"", "a".repeat(70_000));
    assert!(compile(&long).is_err());
}

/// The variables of a view column get a time behind their name, from their first
/// assignment on. Compared with Notes.
#[test]
fn variables_of_columns_have_their_own_names() {
    let now = Timedate {
        inner_0: 0x004B_D00F,
        inner_1: 0x8025_8ED8,
    };
    let compile = |source: &str| {
        let formula = Formula::parse(source, &Locale::us()).unwrap();
        formula.compile_column("$1", &Locale::us(), now)
    };
    let expected = "580001001c000a0078000fd04b00d88e25000000000000000000f03f0300\
                    07000c000500093153325300020020000200243105000a0058000fd04b00d88e2500\
                    0500010079002202030007000e0007000930533153325300";
    assert_eq!(compile("x := 1; X + y"), Ok(bytes(expected)));
    let expected = "460008000c00050001007900030007000c00050009305330450002001e0002002431\
                    050001007800000000000000000000400902b301030007000e0007000930533353345300";
    assert_eq!(compile("y; @Do(x := 2)"), Ok(bytes(expected)));
    assert!(compile("SELECT x").is_err());
}

/// Damaged formulas end with an error and never with a crash.
#[test]
fn damaged_formulas_are_refused() {
    let compiled = NOTES.lines().filter_map(|l| l.split('\t').nth(2));
    for compiled in compiled.step_by(7) {
        let compiled = bytes(compiled);
        for end in 0..compiled.len() {
            let _ = Formula::from_compiled(&compiled[..end]);
            for value in [0, 1, 3, 0x7F, 0xAE, 0xAF, 0xFB, 0xFF] {
                let mut damaged = compiled.clone();
                damaged[end] = value;
                if let Ok(formula) = Formula::from_compiled(&damaged) {
                    let _ = formula.source(&locale());
                    let _ = formula.evaluate(&Fields, &settings());
                }
            }
        }
    }
}

#[test]
fn deep_and_endless_formulas_end() {
    for part in ["(", "-", "!", "@Text(", "x:=", "{", "[", "\"", "@If(1;"] {
        assert!(Formula::parse(&part.repeat(100_000), &locale()).is_err());
    }
    let chain = format!("1{}", "+1".repeat(50_000));
    assert_eq!(result(&chain), "50001");
    let expensive = EvaluationError::TooExpensive.to_string();
    for source in [
        "@While(1; 1)",
        r#"x := "ab"; @While(1; x := x + x)"#,
        r#"x := "ab"; @While(1; x := x : x)"#,
        r#"@Repeat("abc"; 1000000000)"#,
        r#"x := "@Eval(x)"; @Eval(x)"#,
    ] {
        assert_eq!(result(source), expensive, "{source}");
    }
}

/// `@Error` spreads, but an impossible calculation is a number of its own.
#[test]
fn errors_spread_as_in_notes() {
    let error = result("@Error");
    for source in [
        "@Error = 1",
        "1 : @Error",
        "@If(@Error; 1; 2)",
        "@Max(1; @Error)",
        "@Error | 0",
        "@IsMember(\"a\"; \"a\") & @Error",
    ] {
        assert_eq!(result(source), error, "{source}");
    }
    assert_eq!(result("@Error & 0"), "0");
    assert_eq!(result("@IfError(@Error; 3)"), "3");
    assert_eq!(result("@Length(@Text(@Error))"), "7");
    assert_eq!(result("@Length(@Text(1 / 0))"), "6");
    assert_eq!(result("@Elements((1 : 2) / (1 : 0))"), "2");
    assert_eq!(result("@IsError((1 / 0) = 1)"), "1");
    assert_eq!(result("(1 / 0) & 1"), "1");
    assert_eq!(result("@Left(\"abc\"; 1 / 0)"), "\"\"");
}

/// Constants as Notes compiled them on 24 December 2026, with German settings.
#[test]
fn date_constants_are_read_as_in_notes() {
    let cases = [
        ("Heute", "00258ED7:FFFFFFFF"),
        ("GMTTomorrow", "00258ED8:FFFFFFFF"),
        ("Yesterday 10:30", "C1258ED6:00342F60"),
        ("10:30 Morgen", "C1258ED8:00342F60"),
        ("Heute x 10:30", "00258ED7:FFFFFFFF"),
        ("Heut", "refused"),
        ("abc Heute", "refused"),
        ("1.2", "00258D91:FFFFFFFF"),
        ("1-2", "00258D91:FFFFFFFF"),
        ("1/2", "00258D91:FFFFFFFF"),
        ("1.2 10:30", "C1258D91:00342F60"),
        ("1.2 - 3.2", "00258D91:FFFFFFFF - 00258D93:FFFFFFFF"),
        ("1.2-3/4", "00258D91:FFFFFFFF - 00258DCE:FFFFFFFF"),
        ("1.2.3.4", "00258D91:FFFFFFFF"),
        ("1.2.3.4.5", "refused"),
        ("1.2.", "refused"),
        ("1.13", "refused"),
        ("2.13.2020", "refused"),
        ("1.2.20", "00258501:FFFFFFFF"),
        ("1.2.99", "0025670B:FFFFFFFF"),
        ("1.2.0002", "001A45DC:FFFFFFFF"),
        ("1 2 2020", "refused"),
        ("1. 2. 2020", "refused"),
        ("1 Jan 2020", "refused"),
        ("10:30 1 Jan 2020", "FFFFFFFF:0039ADA0"),
        ("1.2.2020 (abc)", "00258501:FFFFFFFF"),
        ("1.2.2020x", "refused"),
        ("1.2.2020, 10:30", "00258501:FFFFFFFF"),
        ("1.2.2020 10.30", "00258501:FFFFFFFF"),
        ("1.2.2020 24:00", "refused"),
        ("1.2.2020 x:", "refused"),
        ("10:30 x.", "refused"),
        ("10:30PM", "FFFFFFFF:007B98A0"),
        ("PM 10:30", "FFFFFFFF:007B98A0"),
        ("10:30 AM", "FFFFFFFF:0039ADA0"),
        ("13:00 PM", "refused"),
        ("0:30 PM", "refused"),
        ("1.2.2020 PM", "refused"),
        ("10:30Z", "refused"),
        ("10:30:15:55", "FFFFFFFF:0039B3B3"),
        ("1:59:60:0", "FFFFFFFF:000AFC80"),
        ("10:30 GMT", "FFFFFFFF:003F2BE0"),
        ("GMTHeute 10:30", "00258ED7:0039ADA0"),
        ("1.7.2020 10:30 GDT", "80258598:00342F60"),
        ("1.7.2020 10:30 ZE2", "42258598:002EB120"),
        ("1.7.2020 10:30 ZW5", "C1258598:002EB120"),
        ("1.7.2020 10:30 ZE5C", "75258598:001A17B0"),
        ("1.2.2020 10:30 GMT.", "C1258501:00342F60"),
        (
            "3.2.2020 - 1.2.2020",
            "00258501:FFFFFFFF - 00258503:FFFFFFFF",
        ),
        ("11:30 - 10:30", "FFFFFFFF:003F2BE0 - FFFFFFFF:0039ADA0"),
        ("1.2.2020 - ", "refused"),
        ("1.2.2020 - 7:15", "refused"),
        ("10:30 - Morgen", "refused"),
        (
            "1.2.2020 - 3.2.2020 10:30",
            "41258501:00342F60 - C1258503:00342F60",
        ),
        (
            "1.7.2020 10:30 - 1.2.2021",
            "C1258598:002EB120 - C125866F:00342F60",
        ),
        (
            "1.2.2020 10:30 GMT - 1.7.2021",
            "00258501:0039ADA0 - 00258705:0039ADA0",
        ),
        (
            "1.7.2020 11:30 - 10:30",
            "C1258598:002EB120 - C1258598:00342F60",
        ),
        (
            "7:15 EST - 1.7.2020 10:30 EDT",
            "85258598:004FA6A0 - 85258598:005EC1D0",
        ),
        ("29.3.2020 2:15", "C125853A:0006DDD0"),
        ("29.3.2020 3:00", "C125853A:00057E40"),
        ("25.10.2020 0:59", "C125860B:007E4050"),
        ("25.10.2020 1:00", "C125860C:00000000"),
    ];
    let settings = Settings {
        now: Timedate::from_iso8601("2026-12-24T10:00:00Z").unwrap(),
        locale: Locale::german(),
        user_name: String::new(),
    };
    let show = |time: Timedate| format!("{:08X}:{:08X}", time.inner_1, time.inner_0);
    for (text, expected) in cases {
        let source = format!("[{text}]");
        let found = match Formula::parse(&source, &settings.locale) {
            Err(_) => "refused".to_owned(),
            Ok(formula) => match formula.evaluate(&(), &settings).unwrap().value {
                Value::Time(times) => match times[0] {
                    TimeEntry::One(time) => show(time),
                    TimeEntry::Range(a, b) => format!("{} - {}", show(a), show(b)),
                },
                other => format!("{other:?}"),
            },
        };
        assert_eq!(found, expected, "{source}");
    }
    // A constant without a year keeps its text, and may fail in other years.
    let formula = Formula::parse("[29.2]", &settings.locale).unwrap();
    assert_eq!(formula.source(&settings.locale), "[29.2]");
    let value = formula.evaluate(&(), &settings).unwrap().value;
    assert_eq!(value, Value::Error(FormulaError::NOT_A_TIME));
    assert!(Formula::parse("[1.2]", &Locale::us()).is_err());
    assert!(Formula::parse("[2/13]", &Locale::us()).is_ok());
}

#[test]
fn syntax_errors_tell_the_place() {
    let error = |source: &str| {
        let error = Formula::parse(source, &locale()).unwrap_err();
        (error.position, error.code)
    };
    assert_eq!(error("1 + @Foo(2)"), (4, FormulaError::UNKNOWN_FUNCTION));
    assert_eq!(error("1 2").1, FormulaError::OPERATOR_EXPECTED);
    assert_eq!(error("x := 1").1, FormulaError::NO_MAIN_EXPRESSION);
    for source in ["", "(1", "1 +", "@If(1;", "\"abc", "{abc", "[31.2.2020]"] {
        assert!(Formula::parse(source, &locale()).is_err(), "{source}");
    }
}

#[test]
fn numbers_and_dates_follow_the_locale() {
    let german = Formula::parse("x := 1,5 : [1.2.2020 10:30]; x", &locale()).unwrap();
    assert_eq!(
        german.source(&Locale::us()),
        "x := 1.5 : [02/01/2020 09:30:00 AM]; x"
    );
}

#[test]
fn fields_are_set_in_the_result_only() {
    let source = r#"FIELD Subject := "new"; @SetField("Other"; Num + 1); FIELD Num := @DeleteField;
        Subject + @If(@IsAvailable(Num); "yes"; "no")"#;
    let evaluation = evaluate(source).unwrap();
    assert_eq!(show(&evaluation.value), r#""newno""#);
    let fields = [
        ("Subject", Value::text("new")),
        ("Other", Value::number(5.5)),
        ("Num", Value::Unavailable),
    ];
    let expected: Vec<_> = fields.map(|(name, value)| (name.to_string(), value)).into();
    assert_eq!(evaluation.fields, expected);
}

#[test]
fn the_document_answers_what_formulas_cannot_know() {
    assert_eq!(result("@DbTitle + 1"), "error 0x053C");
    assert_eq!(result("@DbTitle"), r#""Books""#);
    assert_eq!(result("@DbLookup(1;2;3;4;5)"), "@DbLookup is not supported");
    assert_eq!(result("@UserName"), r#""CN=Anna Berg/O=Acme""#);
}

/// Notes takes the zone of the computer if Windows does not know one.
#[test]
fn only_some_time_zones_are_known() {
    let unsupported = "@TimeZoneToText is not supported";
    for zone in ["", "Z=5", "Z=0$DO=0$ZX=$ZN=UTC", "Z=0$DO=0$ZX=216$ZN=GMT"] {
        let source = format!("@TimeZoneToText(\"{zone}\"; \"S\")");
        assert_eq!(result(&source), unsupported, "{zone}");
    }
    let name = "@TimeZoneToText(@GetCurrentTimeZone)";
    assert_eq!(result(name), unsupported);
}

/// Universal IDs, rich text and objects are compared as a whole.
#[test]
fn values_of_other_types_can_be_compared() {
    struct Response;
    impl FormulaDocument for Response {
        fn item(&self, name: &str) -> Option<Value> {
            match name {
                "$REF" => Value::universal_id("0123456789ABCDEF0011223344556677"),
                "Part" => Some(Value::Other(crate::FieldKind::Unknown, Vec::new())),
                _ => None,
            }
        }
    }
    let result = |source: &str| {
        let formula = Formula::parse(source, &locale()).unwrap();
        let evaluation = formula.evaluate(&Response, &settings());
        evaluation.map_or_else(|e| e.to_string(), |e| show(&e.value))
    };
    for (source, expected) in [
        ("@Text($REF)", r#""0123456789ABCDEF0011223344556677""#),
        ("$REF = $REF", "1"),
        ("$REF != $REF", "1"),
        ("$REF = \"\"", "0"),
        ("$REF != \"\"", "1"),
        ("@IsAvailable($REF)", "1"),
        ("@IsText($REF)", "0"),
        ("@Elements($REF)", "0"),
        ("@Count($REF)", "1"),
        ("$REF : $REF", "error 0x053F"),
        ("\"a\" : $REF", "error 0x053C"),
        ("$REF + \"a\"", "error 0x0534"),
        ("$REF < $REF", "error 0x0534"),
        ("@Left($REF; 3)", "error 0x053C"),
        ("@Subset($REF; 1)", "error 0x053F"),
        ("@If($REF; 1; 2)", "error 0x053D"),
        ("@IsAvailable(Part)", "1"),
        ("Part", "the formula reads a field that is not supported"),
    ] {
        assert_eq!(result(source), expected, "{source}");
    }
}

#[test]
fn view_columns_can_use_the_ones_before() {
    let formula = |source| Formula::parse(source, &locale()).unwrap();
    let formulas = [
        formula("x := \"a\"; x + \"b\""),
        formula("$1 + \"c\" + x"),
        formula("@DbTitle"),
        formula("$3"),
    ];
    let columns = [
        ("$1", Some(&formulas[0])),
        ("$2", Some(&formulas[1])),
        ("$3", Some(&formulas[2])),
        ("$4", Some(&formulas[3])),
        ("Missing", None),
    ];
    let values = evaluate_columns(&columns, &(), &settings());
    // Variables are not shared, and a missing field is an empty text.
    assert_eq!(values[0], Ok(Some(Value::text("ab"))));
    assert_eq!(values[1], Ok(Some(Value::text("abc"))));
    assert!(matches!(values[2], Err(EvaluationError::Unsupported(_))));
    assert_eq!(values[3], values[2]);
    assert_eq!(values[4], Ok(None));
}

#[test]
fn functions_are_found_anywhere_in_a_formula() {
    let calls = |source| {
        let formula = Formula::parse(source, &locale()).unwrap();
        formula.calls("AllDescendants")
    };
    assert!(calls("SELECT Form = \"T\" | @AllDescendants"));
    assert!(calls("x := @If(1; 2; -(@AllDescendants)); SELECT x"));
    assert!(!calls("SELECT @AllChildren | AllDescendants = 1"));
}

#[test]
fn hierarchical_names_get_their_usual_order() {
    let name = |action, text| result(&format!("@Name([{action}]; \"{text}\")"));
    let cases = [
        (
            "C=AT/O=Acme/OU=IT/CN=Anna",
            "Anna/IT/Acme/AT",
            "CN=Anna/OU=IT/O=Acme/C=AT",
        ),
        (
            "CN=Anna/OU=www.acme.com/news/O=Acme",
            "Anna/www.acme.com/news/Acme",
            "CN=Anna/OU=www.acme.com/OU=news/O=Acme",
        ),
        ("/OU=IT/O=Acme", "/IT/Acme", "OU=IT/O=Acme"),
        // It would become a country.
        ("CN=Anna/O=AC", "Anna/O=AC", "CN=Anna/O=AC"),
        ("Anna/AT", "Anna/AT", "CN=Anna/C=AT"),
        // Unknown, repeated or missing parts.
        (
            "CN=Anna/L=Wien/O=Acme",
            "CN=Anna/L=Wien/O=Acme",
            "CN=Anna/L=Wien/O=Acme",
        ),
        (
            "CN=Anna/O=A1x/O=B2x",
            "CN=Anna/O=A1x/O=B2x",
            "CN=Anna/O=A1x/O=B2x",
        ),
        ("CN=Anna/OU=IT", "CN=Anna/OU=IT", "CN=Anna/OU=IT"),
    ];
    for (text, short, long) in cases {
        assert_eq!(name("Abbreviate", text), result(&format!("\"{short}\"")));
        assert_eq!(name("Canonicalize", text), result(&format!("\"{long}\"")));
    }
    assert_eq!(
        name("HierarchyOnly", "CN=Anna/OU=IT/O=Acme"),
        result("\"OU=IT/O=Acme\"")
    );
}
