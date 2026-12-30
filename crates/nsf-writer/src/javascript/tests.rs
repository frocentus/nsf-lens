use super::*;

/// The marked part of the script and the message: `var ‹1› = 2`.
#[track_caller]
fn finds(place: ScriptPlace, marked: &str, message: &str) {
    let source = marked.replace(['‹', '›'], "");
    let found = check_javascript(&source, place);
    let [problem] = &found[..] else {
        panic!("{source}: {found:?}");
    };
    let line = source.split('\n').nth(problem.line).unwrap();
    let before: usize = source
        .split('\n')
        .take(problem.line)
        .map(|l| l.len() + 1)
        .sum();
    let (start, end) = (before + problem.start, before + problem.end);
    assert!(line.is_ascii());
    let shown = format!(
        "{}‹{}›{}",
        &source[..start],
        &source[start..end],
        &source[end..]
    );
    assert_eq!((&shown[..], &problem.message[..]), (marked, message));
}

#[track_caller]
fn accepts(place: ScriptPlace, sources: &[&str]) {
    for source in sources {
        assert_eq!(check_javascript(source, place), [], "{source}");
    }
}

#[track_caller]
fn refuses(place: ScriptPlace, sources: &[&str]) {
    for source in sources {
        assert_eq!(check_javascript(source, place).len(), 1, "{source}");
    }
}

use ScriptPlace::{Event, Page, Server};

#[test]
fn shows_the_place_of_a_mistake() {
    let operator = "';' or an operator is expected here";
    finds(Page, "var a = 1;\nvar ‹1› = 2;", "a name is expected here");
    finds(Page, "var ‹if› = 2;", "if cannot be a name");
    finds(Page, "alert(\"a\"‹;›", "',' or ')' is expected here");
    finds(Page, "f‹(›a", "this ( is never closed");
    finds(
        Page,
        "function f() ‹{›\n  if (a) {\n  }\n",
        "this { is never closed",
    );
    finds(Page, "a = b ‹c›;", operator);
    finds(Page, "‹}›", "} is not possible here");
    finds(Page, "a = ‹\"b›\nc = 1;", "this text has no end");
    finds(Page, "a();\n‹/*› b", "this comment has no end");
    finds(Page, "a = (1) ‹=>› b", "in front of => are no parameters");
    finds(Event, "‹1› = a", "nothing can be assigned to this");
    finds(
        Event,
        "if (a) ‹break›;",
        "break is only possible in a loop or in switch",
    );
    finds(Page, "‹return› a;", "return is only possible in a function");
    finds(Page, "a = ‹3px›;", "this is no number");
    finds(Page, "a = ‹#›;", "the character # is not possible here");
}

#[test]
fn counts_like_editors() {
    // Emojis are two units, umlauts are one.
    let found = check_javascript("x = '\u{1F600}\u{e4}' 1", Page);
    assert_eq!((found[0].line, found[0].start, found[0].end), (0, 10, 11));
    let found = check_javascript("a;\r\nb 1\r\n", Page);
    assert_eq!((found[0].line, found[0].start, found[0].end), (1, 2, 3));
    // A text over several lines ends with the first one.
    let found = check_javascript("a;\r\n`b\r\nc", Page);
    assert_eq!((found[0].line, found[0].start, found[0].end), (1, 0, 1));
}

#[test]
fn knows_the_language_of_browsers() {
    accepts(
        Page,
        &[
            "",
            "<!-- hidden\nvar a = 1 // -->",
            "a = b\nc = d\n++e",
            "a = b / c / d; e = /[/]\\//gi.test(f) ? /a/ : 1 / 2",
            "if (a) b; else if (c) d; else { e }",
            "for (var i = 0, n = a.length; i < n; i++) if (!a[i]) continue",
            "for (var k in o) for (const [a, { b = 1 }] of c) d: for (;;) break d",
            "do a(); while (b) c()",
            "switch (a) { case 1: case 2: b(); break; default: c() }",
            "try { a() } catch (e) { b() } finally { c() } try { a() } catch { }",
            "x = { a: 1, 'b': 2, 3: 4, if: 5, get c() { return 1 }, d() {}, [e]: 6, f, ...g, }",
            "({ a = 1 } = b); [c, d = 2, ...e] = f; ({ a: b.c } = d)",
            "f = async (a, { b } = {}) => { await a }; g = async => async; h = a => b => ({})",
            "class A extends B { static #x = 1; get y() { return this.#x } constructor() { super() } }",
            "function* g() { const a = yield; yield* a } async function h() { for await (a of b) ; }",
            "`a ${b + `c ${d}`} e`; f`g`; a?.b?.[c]?.(d) ?? e; a ??= b ** c; 1_000n",
            "var let_, of, async, get, set, \u{e4}\u{f6}, $_1, \\u0061b",
            "document.forms[0].Field.value = 'a\\\nb'; void 0; typeof a === 'b'; delete a.b",
            "a = 0x1F + 010 + 08.5 + .5 + 1. + 1e-3 + 0b1 + 0o7",
            "label: { break label }",
            "import a, { b as c } from 'd'; export default function () {}\nexport const e = 1",
            "import a from 'b'; const c = await a(); await import(`d`)",
            // The engine of the Notes client has conditions there.
            "try { a } catch (e if e.b) { c }",
        ],
    );
    accepts(
        Event,
        &["return confirm('a')", "if (a) return\nreturn false"],
    );
    refuses(
        Page,
        &[
            "a = ",
            "if (a { b }",
            "if (a)) { b }",
            "f(a b)",
            "[a b]",
            "x = { a: 1 b: 2 }",
            "function (a) {}",
            "var a = 1 b",
            "for (a; b) c",
            "try { a }",
            "else { }",
            "a = = b",
            "a => b => ",
            "() + 1",
            "{ a = 1 ",
            "x = { a = 1 }",
            "const a;",
            "`a ${b`",
            "a?.b = 1",
            "-a ** b",
            "'\\x1'",
            "/a/xyz",
            "/a",
            "while (a) function",
            "class { }",
            "a.1",
            "let let_ of",
            "case 1:",
            "new",
            "x = y +",
            "\u{201C}a\u{201D}",
        ],
    );
}

#[test]
fn knows_the_engine_of_the_server() {
    accepts(
        Server,
        &[
            "var doc:NotesDocument = currentDocument.getDocument(), n:int = 1;",
            "function f(a:java.util.Vector, b):NotesView { return @If(a, @DbName(), @ThisName) }",
            "import Tools; importPackage(java.util); @UserName()",
            "import com.ibm.xsp.extlib.util",
            "for (var e:NotesViewEntry in list) { e.recycle() }",
            "synchronized (applicationScope) { a() } __profile(\"a\") { b() }",
            "return",
            "return a",
            "var let = 1; async = let; of = yield",
            "try { a() } catch (e) { b() }",
            // Its grammar is more generous than others in some places.
            "x = [1, 2 3]; y = 5d; throw a b()",
            "a = int; b = @",
        ],
    );
    let unknown = "server JavaScript does not know let";
    finds(Server, "‹let› a = 1", unknown);
    let comma = "server JavaScript needs another property behind the comma";
    finds(Server, "a = { b: 1, ‹}›", comma);
    refuses(
        Server,
        &[
            "const a = 1",
            "class A {}",
            "a => b",
            "`a`",
            "a?.b",
            "a ** b",
            "f(...a)",
            "x = { class: 1 }",
            "a.class",
            "var int = 1",
            "function f(a = 1) {}",
            "for (a of b) c",
            "x = { a, b }",
            "f(a,)",
            "a = 08",
            "var a:1",
            "'a\\\nb'",
            // It takes `++` as a part of the line above.
            "a = b\n++c",
        ],
    );
    // Types are only known there.
    refuses(Page, &["var a:String", "@UserName()"]);
}

#[test]
fn is_silent_when_it_is_not_sure() {
    // The rest of a header can be HTML.
    accepts(
        Page,
        &["a = 1;\n</script>\n<style> b { } </style>\n<script>"],
    );
    accepts(
        Page,
        &[&"(".repeat(5000), &"[".repeat(5000), &"{".repeat(5000)],
    );
    accepts(Page, &[&"!".repeat(100_000), &"a ? b : ".repeat(5000)]);
    accepts(
        Server,
        &[&"new ".repeat(5000), &"a=function(){".repeat(5000)],
    );
    // Long, but not deep.
    accepts(
        Page,
        &[&format!("a{}", " + b".repeat(5000)), &"a;".repeat(50_000)],
    );
    let many = format!("{} else {{}}", vec!["if (a) b;"; 5000].join(" else "));
    accepts(Page, &[&many]);
}

#[test]
fn reads_the_sections_of_design_files() {
    let text = "title: Order\n\n---- form, JS header (JavaScript) ----\nreturn 1\n\n\
                ---- button OK, onClick (JavaScript) ----\nreturn 1\n\n\
                ---- form, JS header (client) (JavaScript) ----\nreturn 1\n\n\
                ---- field A, onChange (JavaScript) ----\na = 1\nb = ;\n\n\
                ---- text ----\nb = ;\n\n\
                ---- form (formula) ----\nb = ;\n\n\
                ---- control, value (server JavaScript) ----\nvar a:String\nlet b = 1";
    let found = check_file_javascript("forms/Order.txt", text);
    let lines: Vec<usize> = found.iter().map(|p| p.line).collect();
    assert_eq!(lines, [3, 13, 23]);
}

#[test]
fn chooses_the_language_by_the_file() {
    let lines = |path: &str, text: &str| check_file_javascript(path, text).len();
    assert_eq!(lines("script-libraries/a.js", "var a:String"), 1);
    assert_eq!(lines("script-libraries/a.JSS", "var a:String"), 0);
    assert_eq!(lines("script-libraries/a.lss", "var a:String"), 0);
    assert_eq!(lines("agents/a.js", "return 1"), 0);
    assert_eq!(
        lines("c:\\design\\xpages\\a.xsp", "<a b='#{javascript:a b}'/>"),
        1
    );
    assert_eq!(lines("js", "var a:String"), 0);
}

/// The marked parts of an XPage are its mistakes.
#[track_caller]
fn xpage(marked: &str) {
    let source = marked.replace(['‹', '›'], "");
    let mut shown = source.clone();
    for problem in check_xpage_javascript(&source).iter().rev() {
        let before: usize = source
            .split('\n')
            .take(problem.line)
            .map(|l| l.len() + 1)
            .sum();
        shown.insert(before + problem.end, '›');
        shown.insert(before + problem.start, '‹');
    }
    assert_eq!(shown, marked);
}

#[test]
fn finds_mistakes_in_xpages() {
    xpage(
        "<?xml version=\"1.0\"?>\n<!-- #{javascript:a b} -->\n<xp:view>\n\
         <xp:text value=\"#{javascript:a &lt; b &amp;&amp; ‹&lt;› c}\" id=\"a\"/>\n\
         <xp:text value='#{document1.a} #{javascript:a} b ${javascript:c ‹d›}'>\n\
         <xp:this.rendered><![CDATA[#{javascript:var a:String = \"}\";\nif (a) {\n  ‹)›\n}}]]>\n\
         </xp:this.rendered></xp:text></xp:view>",
    );
    // The last brace counts, even in a comment.
    xpage("<a b=\"#{javascript:// nothing}\"/><a><![CDATA[#{javascript:c // d}]]></a>");
    xpage("<a b=\"#{javascript:c(‹}›\"/><a b=\"#{javascript:if (a) { b }‹}›}\"/>");
    // An expression language, and what only looks like it.
    xpage("<a b=\"#{empty a.b ? c d : e}\" c=\"#{ a\" d=\"$ {\"/>");
}

#[test]
fn finds_mistakes_in_scripts_of_xpages() {
    let script = |code: &str| {
        let handler = "<xp:eventHandler event=\"onclick\" submit=\"false\"><xp:this.script>";
        xpage(&format!(
            "{handler}<![CDATA[{code}]]></xp:this.script></xp:eventHandler>"
        ));
    };
    script("return confirm('#{id:a}') ‹b›");
    script("var a = \"#{javascript:strings.a}\"; b‹(›");
    script("var a = '#{javascript:strings ‹a›}'; b(");
    // The server can write anything here.
    script("var a = #{javascript:a}; b(");
    script("#{javascript:a}");
    xpage("<xp:button onclick=\"a(‹;›\" value=\"a(;\"/>");
    xpage("<xp:scriptBlock><xp:this.value><![CDATA[a(‹;›]]></xp:this.value></xp:scriptBlock>");
    // It is a template.
    xpage("<xp:scriptBlock type=\"text/x\"><xp:this.value>a(;</xp:this.value></xp:scriptBlock>");
    xpage("<xp:text><xp:this.value>a(;</xp:this.value></xp:text>");
}

#[test]
fn reads_xpages_that_are_not_finished() {
    let whole = "<!-- a --><?b?><c d=\"&lt;&#65;&#x41;&nope;\" e='#{javascript:f(1)}'>\
                 <![CDATA[#{javascript:g}]]>&amp;</c>";
    for end in 0..whole.len() {
        check_xpage_javascript(&whole[..end]);
        check_xpage_javascript(&whole[end..]);
    }
}
