use super::*;

/// Libraries by their names; others do not exist.
struct Libraries<'a>(&'a [(&'a str, &'a str)]);

impl Sources for Libraries<'_> {
    fn library(&self, name: &str) -> Found {
        let found = self.0.iter().find(|(n, _)| n.eq_ignore_ascii_case(name));
        found.map_or(Found::Missing, |(_, source)| {
            Found::Source((*source).to_string())
        })
    }
}

fn check_script(source: &str, sources: &dyn Sources) -> Vec<Problem> {
    ScriptChecker::default().check_script(source, sources)
}

struct Nothing;

impl Sources for Nothing {
    fn library(&self, _name: &str) -> Found {
        Found::Unknown
    }
}

/// What is underlined, and why.
fn shown(source: &str, problems: &[Problem]) -> Vec<(String, String)> {
    let lines: Vec<&str> = source.split('\n').collect();
    let show = |p: &Problem| {
        let line: Vec<u16> = lines[p.line].encode_utf16().collect();
        let place = p.start.min(line.len())..p.end.min(line.len());
        (String::from_utf16_lossy(&line[place]), p.message.clone())
    };
    problems.iter().map(show).collect()
}

fn check(source: &str) -> Vec<(String, String)> {
    shown(source, &check_script(source, &Libraries(&[])))
}

/// Checks lines in a procedure with some variables.
fn lines(lines: &str) -> Vec<(String, String)> {
    check(&format!(
        "Option Declare\nSub Initialize\n    Dim n As Integer, s As String, v As Variant\n    \
         Dim a(3) As Integer\n    Dim db As NotesDatabase, doc As NotesDocument\n{lines}\nEnd Sub\n"
    ))
}

#[track_caller]
fn right(text: &str) {
    assert_eq!(lines(text), [], "{text}");
}

#[track_caller]
fn wrong(text: &str, place: &str, message: &str) {
    let expected = [(place.to_string(), message.to_string())];
    assert_eq!(lines(text), expected, "{text}");
}

#[test]
fn accepts_the_whole_language() {
    let source = r#"
%REM
  A comment with "quotes
%END REM
Option Public
Option Declare
Option Compare NoCase
Const LIMIT = 10
Type Entry
    Title As String
    Values(1 To 3) As Double
End Type
Declare Function Beep_ Lib "user32" Alias "MessageBeep" (ByVal kind As Long) As Long
Class Root
    Private list_ List As String
    Public Sub New(first As String)
        list_(first) = {it's "here"}
    End Sub
    Property Get Count As Integer
        ForAll x In list_
            Count = Count + 1
        End ForAll
    End Property
    Sub Delete
    End Sub
End Class
Class More As Root
    Sub New(first As String), Root(first)
    End Sub
    Function Text(ByVal n As Integer) As String
        Text = Format$(n, "0.0") & |lines
of text|
    End Function
End Class
Dim things() As More
Sub Initialize
    On Error GoTo failed
    On Error 13 Resume Next
    Dim session As New NotesSession, doc As NotesDocument
    Dim entry As Entry, i%, total#
    ReDim things(LIMIT) As More
    Set things(0) = New More("a")
    entry.Values(2) = 1.5E3 : entry.Title = "x"
    For i = 0 To LIMIT Step 2
        If i Mod 4 = 0 Then total# = total# + i Else Print "odd"; i, _
            "next"
    Next i
    Set doc = session.CurrentDatabase.CreateDocument
    doc.Subject = things(0).Text(3)
    Call doc.ReplaceItemValue("Total", total#)
    doc.Save True, False
    Select Case things(0).Count
    Case Is > 5, 1 To 3
        MsgBox "few", 64, "Count"
    Case Else
        Do Until i <= 0
            i = i - 1
            If i = 3 Then Exit Do
        Loop
    End Select
    With entry
        .Title = Left$(.Title, 1)
    End With
    GoSub part
    Exit Sub
part:
    Return
failed:
    Print Error$, Err, Erl
    Resume Next
End Sub
"#;
    assert_eq!(check(source), []);
}

#[test]
fn accepts_declarations_of_classes_and_calculated_constants() {
    for source in [
        "Declare Class Box\nDeclare Private Type Size\nDeclare Public Class Crate As Box\n\
         Type Size\nwidth As Long\nEnd Type\nClass Box\nEnd Class\nClass Crate As Box\nEnd Class",
        "Const LENGTH = Len(\"abc\"), PART = UCase$(Left$(\"abc\", 2)), NOTHING_AT_ALL = Null",
        "Option Compare NoCase\nOption Base 1\nSub Initialize\nDim v, t As String\nSet v = Null\n\
         Mid(t, 2) = \"a\": LSet t = \"b\": RSet t = \"c\"\nEnd Sub",
        "Class Box\nPublic title As String\nEnd Class\nSub Add(text As String)\nEnd Sub\nSub Initialize\n\
         Dim b As New Box, d As NotesDocument\nWith b\n.title = \"a\": Add .title\nEnd With\n\
         If b.title = \"a\" GoTo last\nd.~$Hidden = \"b\"\nlast: End Sub",
    ] {
        assert_eq!(check(source), [], "{source}");
    }
    let found = check("Private Declare Class Box\nClass Box\nEnd Class");
    assert_eq!(found.len(), 1, "{found:?}");
}

#[test]
fn finds_wrong_names_and_types() {
    wrong("m = 1", "m", "this name is not declared");
    wrong("n = doc.Save(", "(", "')' is missing after this");
    right("doc.Anything = 1");
    right("Set db = doc.ParentDatabase");
    assert_eq!(lines("db = doc.ParentDatabase").len(), 1);
    assert_eq!(lines("n = \"abc\"").len(), 1);
    right("n = \"12\"");
    right("s = 1");
    assert_eq!(lines("n = 100000").len(), 1);
    assert_eq!(lines("Dim n As Long").len(), 1);
    assert_eq!(lines("Call db.Opne(\"\", \"\")").len(), 1);
    assert_eq!(lines("Dim x As NotesDatabse").len(), 1);
    assert_eq!(lines("s = Left$(s)").len(), 1);
    assert_eq!(lines("a = 1").len(), 1);
}

/// Some methods of the client take every value, and a parameter with `ByVal`
/// takes an object in parentheses.
#[test]
fn accepts_objects_as_values() {
    let declared = "Dim ws As New NotesUIWorkspace\nDim ui As NotesUIDocument\n\
        Dim note As NotesDocument\nDim times As NotesUIScheduler\n";
    for statement in [
        "Call ui.FieldClear(Nothing)",
        "Call ui.FieldSetText(\"a\", note)",
        "Call ws.EditDocument(True, (note))",
        "times.DisplayRooms = False",
        "MsgBox (note)",
        "Set v = Evaluate(\"@Now\", note)",
        "Evaluate |FIELD a := 1;\n@True|, note",
        "v = Execute({Print \"a\"\nPrint \"b\"})",
    ] {
        assert_eq!(lines(&format!("{declared}{statement}")), [], "{statement}");
    }
    let mistake = lines(&format!("{declared}Call note.MakeResponse((note))"));
    assert_eq!(mistake.len(), 1, "{mistake:?}");
}

#[test]
fn accepts_classes_and_arrays() {
    let animals = "Class Animal\n    Public weights() As Double\n    Sub Speak\n    End Sub\n\
        Function Age As Integer\n        Me.Age = 1\n    End Function\n\
        End Class\nClass Dog As Animal\n    Sub Speak\n        Call Animal..Speak\n    End Sub\n\
        End Class\nSub Initialize\n    Dim all List As Dog, numbers(2) As Integer\n    \
        ReDim all(\"a\").weights(3)\n    ReDim Preserve all(\"a\").weights(5) As Double\n    \
        ReDim sizes(3 To 2)\n    ForAll number In numbers\n        Erase number\n    \
        End ForAll\nEnd Sub\n";
    assert_eq!(check(animals), []);
    // Classes and variables have names of their own, a member can have the name
    // of a statement, and Notes does not know the type of a later member yet.
    let source = "Class Cat\n    Private As As Integer\n    Public End As Integer\n    \
        Sub Sleep(i)\n        Sleep 1\n        x = Me.Late.Unknown\n    End Sub\n    \
        Property Get Late As Cat\n    End Property\nEnd Class\nDim cat As Cat\n\
        Dim small(Len(\"abc\")) As Integer\n";
    assert_eq!(check(source), []);
    let mistakes = check(&animals.replace("Dim all List", "Dim a(3 To 2), all List"));
    assert_eq!(mistakes.len(), 1, "{mistakes:?}");
    assert!(mistakes[0].1.contains("lower bound"), "{mistakes:?}");
}

#[test]
fn knows_the_classes_of_notes() {
    let declared = "Dim rich As NotesRichTextItem, item As NotesItem, logger As NotesLog\n\
        Dim element As NotesDOMElementNode, node As NotesDOMNode\n";
    for line in [
        "Print rich.Name; rich.ValueLength",
        "Call rich.AppendRTItem(item)",
        "Set node = element.FirstChild\nSet element = node",
        "Call logger.LogAction(\"a\")",
        "Print element.NodeName; element.TagName",
        "Print rich.Name() & element.TagName()",
        "v = doc.Items()(0).Name()",
    ] {
        assert_eq!(lines(&format!("{declared}{line}")), [], "{line}");
    }
    for (line, place) in [
        ("Call item.AppendRTItem(item)", "AppendRTItem"),
        ("Call rich.AppendRTItem()", "AppendRTItem"),
        ("Set logger = rich", "rich"),
        ("Print rich.Name(1)", "Name"),
        ("Call doc.Send()", "Send"),
    ] {
        let found = lines(&format!("{declared}{line}"));
        assert_eq!(found.len(), 1, "{line}: {found:?}");
        assert_eq!(found[0].0, place, "{line}");
    }
    // Other versions of Notes may have more members.
    let source = "Sub Initialize\n    Dim logger As NotesLog\n    Call logger.Unheard\nEnd Sub\n";
    let found = check_script(source, &Libraries(&[]));
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].severity, Severity::Information);

    let value = "Sub A(ByVal doc As NotesDocument)\nEnd Sub\n";
    let found = check(value);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].1.contains("'ByVal'"), "{found:?}");
}

#[test]
fn finds_wrong_statements() {
    assert_eq!(lines("If n = 1\n    s = \"\"\nEnd If").len(), 1);
    assert_eq!(lines("For n = 1 To 3\ns = \"\"").len(), 1);
    assert_eq!(lines("Next").len(), 1);
    assert_eq!(lines("MsgBox(\"a\", 1)").len(), 1);
    right("MsgBox \"a\", 1");
    right("MsgBox(\"a\")");
    assert_eq!(lines("s = \"open").len(), 1);
    assert_eq!(lines("GoTo nowhere").len(), 1);
    assert_eq!(check("Sub Initialize\n    x = 1\n").len(), 1);
}

#[test]
fn finds_what_is_declared_too_late() {
    let rows = "Type Row\n    Title As String\nEnd Type\n";
    let late = "this has to be declared further above";
    let row = [("Row".to_string(), late.to_string())];
    assert_eq!(check(&format!("Dim r As Row\n{rows}")), row);
    assert_eq!(check(&format!("Sub A(r As Row)\nEnd Sub\n{rows}")), row);
    // Only declarations of own procedures and objects can be in front.
    let forward = "Declare Sub A(r As Row)\n";
    let own = "Sub A(r As Row)\nEnd Sub\n";
    assert_eq!(check(&format!("{forward}{rows}{own}")), []);
    let class = "Class Item\nEnd Class\n";
    assert_eq!(check(&format!("Dim i As Item\n{class}")), []);
    let based = check(&format!("Class Child As Item\nEnd Class\n{class}"));
    assert_eq!(based, [("Item".to_string(), late.to_string())]);

    let new = "'New' is only possible in a procedure";
    let session = [("s".to_string(), new.to_string())];
    assert_eq!(check("Dim s As New NotesSession\n"), session);
    right("Dim other As New NotesSession");
}

#[test]
fn knows_properties_of_the_script() {
    let properties = "Option Declare\nDim size_ As Integer\n\
        Property Get Size As Integer\n    Size = size_\nEnd Property\n\
        Property Set Size As Integer\n    size_ = Size\nEnd Property\n";
    let using = |line: &str| format!("{properties}Sub Initialize\n    {line}\nEnd Sub\n");
    assert_eq!(check(&using("Size = Size + 1")), []);
    assert_eq!(check(&using("Dim Size As String\n    Size = \"a\"")), []);
    assert_eq!(check(&using("Sizes = 1")).len(), 1);
}

#[test]
fn finds_undeclared_objects_of_calls() {
    let source = "Sub Initialize\n    x = y.a\n    Call z.Save(1)\n    Call x.Save(1)\nEnd Sub\n";
    let found = shown(source, &check_script(source, &Libraries(&[])));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "z");
    let design = format!("---- action A, click (LotusScript) ----\n{source}");
    let found = ScriptChecker::default().check_design(&design, &Libraries(&[]));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].severity, Severity::Information);
}

#[test]
fn reads_remarks() {
    assert_eq!(check("%REM\n\"\n%END REM\n"), []);
    assert_eq!(check("%REM\n%REM\n%END REM\n").len(), 1);
    assert_eq!(check("%REM\n").len(), 1);
    assert_eq!(check("%END REM\n").len(), 1);
    assert_eq!(check("%REM\n%REM: a\n%END REM: b\n%ENDREM\n"), []);
    assert_eq!(check("%REM: a\n").len(), 1);
}

#[test]
fn reads_only_what_is_for_windows() {
    for source in [
        "%If WIN32\nDim n As Integer\n%Else\nDim n As Long, Dim\n%End If\n",
        "%If MAC 'not here\n%REM\n%ElseIf Windows\nDim n As Long\n%Else\n|\n%End If\n",
    ] {
        assert_eq!(check(source), [], "{source}");
    }
    let unknown = "%If MAC\nDim n\n%End If\nSub Initialize\n    n = 1\nEnd Sub\n";
    assert_eq!(check(&format!("Option Declare\n{unknown}")).len(), 1);
    for source in [
        "%If WIN32\n",
        "%If WIN32\n%If MAC\n%End If\n",
        "%If WIN32\n%Else\n%Else\n%End If\n",
        "%If WIN32 Or MAC\n%End If\n",
        "%If\n%End If\n",
        "%Else\n",
    ] {
        assert_eq!(check(source).len(), 1, "{source}");
    }
}

#[test]
fn knows_names_with_other_letters() {
    let source = |name: &str| {
        format!(
            "Option Declare\nDim größe·1 As Integer\n\
             Sub Initialize\n    {name} = 1\nEnd Sub\n"
        )
    };
    assert_eq!(check(&source("GRÖßE·1")), []);
    assert_eq!(check(&source("GRÖSSE·1")).len(), 1);
}

#[test]
fn checks_the_procedures_of_events() {
    let source = |handler: &str, call: &str| {
        format!(
            "Dim timer1 As NotesTimer\n{handler}\nSub Initialize\n    \
             Set timer1 = Bind NotesTimer(\"a\")\n    {call}\nEnd Sub\n"
        )
    };
    const CALL: &str = "On Event Alarm From timer1 Call Wake";
    let wake = "Sub Wake(Source As NotesTimer)\nEnd Sub";
    assert_eq!(check(&source(wake, CALL)), []);
    // Nothing is known about this event.
    let other = "On Event Unknown From timer1 Call Wake";
    assert_eq!(check(&source(wake, other)), []);
    for handler in [
        "Sub Wake\nEnd Sub",
        "Sub Wake(Source As NotesTimer, n As Integer)\nEnd Sub",
        "Function Wake(Source As NotesTimer)\nEnd Function",
        "Sub Sleep1(Source As NotesTimer)\nEnd Sub",
    ] {
        let found = check(&source(handler, CALL));
        assert_eq!(found.len(), 1, "{handler}");
        assert_eq!(found[0].0, "Wake");
    }
}

#[test]
fn a_mistake_hides_no_other() {
    let found = lines("n = = 1\ns = 1\nm = 2\nEnd If");
    let places: Vec<&str> = found.iter().map(|(place, _)| place.as_str()).collect();
    assert_eq!(places, ["=", "m", "End"]);
}

#[test]
fn places_count_as_in_editors() {
    let found = lines("s = \"\u{1F600}\u{e4}\" & m");
    assert_eq!(found[0].0, "m");
}

#[test]
fn reads_script_libraries() {
    let libraries = Libraries(&[
        (
            "Tools",
            "Option Public\nUse \"Base\"\nFunction Twice(n As Integer) As Integer\nEnd Function\n\
             Private Sub Hidden\nEnd Sub\n",
        ),
        (
            "Base",
            "Public Const FIRST = 1\nPublic Class Thing\n    Sub Run\n    End Sub\nEnd Class\n",
        ),
    ]);
    let check = |body: &str, sources: &dyn Sources| {
        let source = format!(
            "Option Declare\nUse \"tools\"\nSub Initialize\n    Dim n As Integer, t As New Thing\n    \
             {body}\nEnd Sub\n"
        );
        shown(&source, &check_script(&source, sources))
    };
    assert_eq!(
        check("n = Twice(n) + FIRST\n    Call t.Run", &libraries),
        []
    );
    assert_eq!(check("Call t.Rum", &libraries)[0].0, "Rum");
    assert_eq!(check("n = Twice(n, n)", &libraries).len(), 1);
    assert_eq!(check("n = Twise(n)", &libraries)[0].0, "Twise");
    assert_eq!(check("Hidden", &libraries)[0].0, "Hidden");

    // Without the library, nobody knows what its names are.
    let source = "Option Declare\nUse \"tools\"\nSub Initialize\n    n = Twise(2)\nEnd Sub\n";
    let found = check_script(source, &Nothing);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].severity, Severity::Information);
    let found = check_script(source, &Libraries(&[]));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].severity, Severity::Error);
    assert_eq!((found[0].line, found[0].start), (1, 4));
    let source = "Option Declare\n%INCLUDE \"names\"\nSub Initialize\n    n = 2\nEnd Sub\n";
    let found = check_script(source, &Nothing);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].severity, Severity::Information);
    assert_eq!(found[0].line, 1);
}

#[test]
fn knows_the_classes_for_java() {
    struct Java;
    impl Sources for Java {
        fn library(&self, name: &str) -> Found {
            match name {
                "Shapes" => Found::Java,
                _ => Found::Missing,
            }
        }
    }
    let check = |options: &str, line: &str| {
        let source = format!(
            "Option Declare\n{options}\nSub Initialize\n    Dim s As JavaSession, o As JavaObject\n    \
             {line}\nEnd Sub\n"
        );
        shown(&source, &check_script(&source, &Java))
    };
    let line = "Set s = New JavaSession\n    Set o = s.GetClass(\"A\").CreateObject()\n    \
                Print o.area(1), o.size\n    o.size = 2\n    Print s.GetClass(\"A\").hello(\"b\")";
    for options in ["UseLSX \"*javacon\"", "Use \"Shapes\""] {
        assert_eq!(check(options, line), []);
        let found = check(options, "Print o.area(x)");
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].0, "x");
        let found = check(options, "Call s.GetClass()");
        assert_eq!(found.len(), 1, "{found:?}");
        // The elements of a collection have a class.
        let each = "ForAll m In s.GetClass(\"A\").GetClassMethods()\n    \
                    Print m.MethodName, m.Nothere\n    End ForAll";
        let found = check(options, each);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].0, "Nothere");
    }
    let found = check("", "Print 1");
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].1.contains("UseLSX"), "{found:?}");
    // What other extensions add is not known.
    assert_eq!(check("UseLSX \"*other\"", "Print s.Nothere"), []);
}

#[test]
fn finds_public_names_of_two_scripts() {
    let libraries = Libraries(&[
        (
            "A",
            "Option Public\nDim counter As Integer\nSub Initialize\nEnd Sub\n",
        ),
        (
            "B",
            "Option Public\nSub Counter\nEnd Sub\nSub Initialize\nEnd Sub\n",
        ),
        ("C", "Private Sub Counter\nEnd Sub\n"),
    ]);
    let check = |source: &str| shown(source, &check_script(source, &libraries));
    let found = check("Use \"A\"\nUse \"B\"\n");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "\"B\"");
    assert!(found[0].1.contains("\"A\" and \"B\""), "{found:?}");
    let found = check("Use \"A\"\nPublic Counter As Long\n");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "Counter");
    // Private names, those of procedures, and the same library again are right.
    for source in [
        "Use \"A\"\nUse \"C\"\n",
        "Use \"A\"\nUse \"a\"\n",
        "Use \"A\"\nDim counter As Long\n",
        "Option Public\nUse \"A\"\nSub Initialize\n    Dim counter As Long\nEnd Sub\n",
    ] {
        assert_eq!(check(source), [], "{source}");
    }
}

#[test]
fn reads_the_scripts_of_a_form() {
    let text = "title: Order\n\n---- text ----\nmissing = 1\n\n---- globals (LotusScript) ----\n\
                Option Declare\nPublic total As Double\nDim own As Double\n\n---- field A, default value (formula) ----\n\
                missing = 1\n\n---- button Sum, click (LotusScript) ----\nOption Declare\n\
                Sub Click(Source As Button)\n    total = 1\n    missing = 1\n    own = 1\nEnd Sub\n\n";
    let found = ScriptChecker::default().check_design(text, &Libraries(&[]));
    let place = found.iter().map(|p| (p.line, p.start, p.end));
    assert_eq!(place.collect::<Vec<_>>(), [(17, 4, 11), (18, 4, 7)]);
}

#[test]
fn survives_what_is_very_deep() {
    let deep = |open: &str, close: &str| {
        let (open, close) = (open.repeat(20_000), close.repeat(20_000));
        lines(&format!("v = {open}1{close}"));
    };
    deep("(", ")");
    deep("Not ", "");
    deep("- ", "");
    deep("Abs(", ")");
    lines(&"If n = 1 Then ".repeat(20_000));
}

#[test]
fn survives_every_beginning_of_a_script() {
    let source = "Class A\n    x As Integer\n    Sub New(b List As String, ByVal c%)\n        \
                  x = c% + Len({a}) : If x > &H1F Then Print #1, x; Else x = -x ^ 2\n    End Sub\n\
                  End Class\n%REM\n|\n%END REM\nSub Initialize\n    Dim a As New A(\"\", 1)\n    \
                  ForAll y In a.x(1, 2).z\n        On Error GoTo 0\n    End ForAll\nEnd Sub\n";
    for end in 0..=source.len() {
        check_script(&source[..end], &Nothing);
        check_script(&source[end..], &Nothing);
    }
}

#[test]
fn declarations_of_other_libraries() {
    let declared = |line: &str| check(&format!("{line}\nSub Initialize\nEnd Sub\n"));
    for right in [
        "Declare Sub Run Lib \"other\" (a As Any, ByVal b As Lmbcs String, c() As Integer)",
        "Declare Function Run Lib \"other\" Alias \"run2\" () As Unicode String",
        "Const Other = \"other\"\nDeclare Function Run& Lib Other (n As Integer)",
        "Static Private Sub Other\nStatic n As Integer\nEnd Sub",
        "Dim t As String * 5",
    ] {
        assert_eq!(declared(right), [], "{right}");
    }
    for (line, place, message) in [
        (
            "Declare Sub Run Lib \"other\"",
            "\"other\"",
            "'(' is missing after this",
        ),
        (
            "Declare Function Run Lib \"other\" ()",
            "Run",
            "a function of another library cannot return this type",
        ),
        (
            "Declare Sub Run Lib \"other\" (a As Lmbcs String)",
            "a",
            "'ByVal' is needed in front, because of the type",
        ),
        (
            "Dim a As Unicode String",
            "Unicode",
            "this type is only possible in a declaration with 'Lib'",
        ),
        (
            "Private Static Sub Other\nEnd Sub",
            "Static",
            "'Static' has to be the first word",
        ),
        (
            "Class One\nSub Go\nStatic n As Integer\nEnd Sub\nEnd Class",
            "Static",
            "a method cannot have static variables",
        ),
        (
            "Dim t As String * 0",
            "0",
            "a string cannot have this length",
        ),
    ] {
        let expected = [(place.to_string(), message.to_string())];
        assert_eq!(declared(line), expected, "{line}");
    }
}

#[test]
fn functions_that_were_missing() {
    right("SetAttr s, 1 : n = GetAttr(s) : v = ShellId(s, 1)");
    right("AppActivate s");
    right("CreateObject(\"a.b\").c");
    right("Dim t As String * 3\nFor t = 1 To 2\nNext");
    wrong("SetAttr = 1", "=", "a value is expected here");
}

#[test]
fn java_methods_can_have_any_name() {
    // Notes compiles this for all words of the language.
    for word in [
        "and", "mod", "End", "next", "rem", "is", "string", "left", "New",
    ] {
        let script = format!(
            "UseLSX \"*javacon\"\nSub Initialize\nDim o As JavaObject\nPrint o.{word}()\n\
             Call o.{word}(1)\nSet o = o.{word}\nEnd Sub\n"
        );
        assert_eq!(check_script(&script, &Nothing), [], "{word}");
    }
}

#[test]
fn numbers_in_texts_and_with_exponents() {
    right("n = \"&HFF\" : n = 1 + \"&H10\" : n = 1D3 + 1.5d-2");
    right("Dim b As Boolean\nb = \"True\" : b = \"false\"");
    wrong("n = \"&HX\"", "\"&HX\"", "this text is no number");
    wrong("n = \"True\"", "\"True\"", "this text is no number");
}

#[test]
fn elements_of_results() {
    let script = |line: &str| {
        format!(
            "Property Get Part(n As Integer) As Variant\nEnd Property\n\
             Property Get Size(n As Integer) As Integer\nEnd Property\n\
             Sub Initialize\nDim v As Variant\n{line}\nEnd Sub\n"
        )
    };
    assert_eq!(check_script(&script("v = Part(1)(0)"), &Nothing), []);
    assert_ne!(check_script(&script("v = Size(1)(0)"), &Nothing), []);
    assert_ne!(check_script(&script("v = v(1)(0)"), &Nothing), []);
}

#[test]
fn statements_for_letters_and_loops() {
    let script = "DefInt A-C\nDefStr D\nSub Initialize\nDim v As Variant\n\
                  For a = 1 To 2\nFor b = 1 To 2\nNext b, a\n\
                  If v IsA \"Other\" Then End 3\nEnd Sub\n";
    assert_eq!(check_script(script, &Nothing), []);
}
