//! `nsf-lens mcp`: a server for the Model Context Protocol, with which AI
//! programs and editors read databases. The messages are lines with JSON.
//!
//! It answers clients of the version 2026-07-28, in which each request has its
//! own version, and older ones, which begin with `initialize`.

use std::io::{BufRead, ErrorKind, Read as _, Write};

use serde_json::{json, Map, Value};

use crate::tools::Tools;

const VERSION: &str = "2026-07-28";
/// Those that begin with `initialize`, the newest first.
const OLD_VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const KEY_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const KEY_CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
const KEY_SERVER: &str = "io.modelcontextprotocol/serverInfo";

const PARSE_ERROR: i32 = -32700;
const INVALID_REQUEST: i32 = -32600;
const UNKNOWN_METHOD: i32 = -32601;
const INVALID_PARAMS: i32 = -32602;
const UNSUPPORTED_VERSION: i32 = -32022;

/// Longer requests are not read.
const MAX_SIZE: usize = 64 << 20;

/// How long clients can keep the list of tools, which never changes.
const KEEP_MS: u32 = 3_600_000;

struct Failure {
    code: i32,
    message: String,
    data: Option<Value>,
}

fn failure(code: i32, message: impl Into<String>) -> Failure {
    Failure {
        code,
        message: message.into(),
        data: None,
    }
}

fn answer_to(id: Value, result: Result<Value, Failure>) -> Value {
    match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err(failure) => {
            let mut error = json!({ "code": failure.code, "message": failure.message });
            if let Some(data) = failure.data {
                error["data"] = data;
            }
            json!({ "jsonrpc": "2.0", "id": id, "error": error })
        }
    }
}

/// Reads up to the end of a line without keeping it.
fn skip_line(input: &mut impl BufRead) -> std::io::Result<()> {
    loop {
        let part = match input.fill_buf() {
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            part => part?,
        };
        let end = part.iter().position(|b| *b == b'\n');
        let is_end = end.is_some() || part.is_empty();
        let used = end.map_or(part.len(), |at| at + 1);
        input.consume(used);
        if is_end {
            return Ok(());
        }
    }
}

pub struct Server {
    tools: Tools,
    /// A client of an older version has begun.
    initialized: bool,
}

impl Server {
    pub fn new(tools: Tools) -> Self {
        Self {
            tools,
            initialized: false,
        }
    }

    /// Answer requests until the input ends.
    pub fn run(&mut self, mut input: impl BufRead, mut output: impl Write) -> std::io::Result<()> {
        let mut line = Vec::new();
        // One byte more for the line break.
        while (&mut input)
            .take(MAX_SIZE as u64 + 1)
            .read_until(b'\n', &mut line)?
            > 0
        {
            let answer = match line.len() > MAX_SIZE && !line.ends_with(b"\n") {
                true => {
                    skip_line(&mut input)?;
                    let message = format!("the request has more than {MAX_SIZE} bytes");
                    Some(answer_to(
                        Value::Null,
                        Err(failure(INVALID_REQUEST, message)),
                    ))
                }
                false => self.answer(&line),
            };
            if let Some(answer) = answer {
                // Without line breaks, as they are escaped in texts.
                writeln!(output, "{answer}")?;
                output.flush()?;
            }
            line.clear();
        }
        Ok(())
    }

    /// The answer to a message, if it needs one.
    fn answer(&mut self, line: &[u8]) -> Option<Value> {
        if line.iter().all(u8::is_ascii_whitespace) {
            return None;
        }
        let (id, result) = match serde_json::from_slice::<Value>(line) {
            Err(e) => (
                Value::Null,
                Err(failure(PARSE_ERROR, format!("this is no JSON: {e}"))),
            ),
            Ok(Value::Object(message)) => {
                let id = message.get("id").filter(|i| i.is_string() || i.is_number());
                match (id, message.get("method")) {
                    (Some(id), Some(Value::String(method))) => {
                        (id.clone(), self.result(method, message.get("params")))
                    }
                    // Notifications have no answer, and we send no requests.
                    (None, Some(Value::String(_))) if !message.contains_key("id") => return None,
                    (_, None) if message.contains_key("result") => return None,
                    (_, None) if message.contains_key("error") => return None,
                    (id, _) => (
                        id.cloned().unwrap_or_default(),
                        Err(failure(INVALID_REQUEST, "this is no request")),
                    ),
                }
            }
            Ok(_) => (
                Value::Null,
                Err(failure(INVALID_REQUEST, "a message has to be an object")),
            ),
        };
        Some(answer_to(id, result))
    }

    fn result(&mut self, method: &str, params: Option<&Value>) -> Result<Value, Failure> {
        let empty = Map::new();
        let params = match params {
            None => &empty,
            Some(Value::Object(params)) => params,
            Some(_) => return Err(failure(INVALID_PARAMS, "params has to be an object")),
        };
        let info = json!({ "name": "nsf-lens", "version": env!("CARGO_PKG_VERSION") });
        if method == "initialize" {
            self.initialized = true;
            let wanted = params.get("protocolVersion").and_then(Value::as_str);
            let version = OLD_VERSIONS.iter().find(|v| Some(**v) == wanted);
            return Ok(json!({
                "protocolVersion": version.unwrap_or(&OLD_VERSIONS[0]),
                "capabilities": { "tools": {} },
                "serverInfo": info,
                "instructions": self.tools.instructions(),
            }));
        }
        let meta = params.get("_meta");
        let version = meta.and_then(|m| m.get(KEY_VERSION));
        if version.is_none() && self.initialized {
            return match method {
                "ping" => Ok(json!({})),
                _ => self.request(method, params),
            };
        }
        match version.and_then(Value::as_str) {
            Some(VERSION) => {}
            Some(other) => {
                return Err(Failure {
                    data: Some(json!({ "supported": [VERSION], "requested": other })),
                    ..failure(UNSUPPORTED_VERSION, "Unsupported protocol version")
                })
            }
            None => {
                let message = format!("_meta needs the text {KEY_VERSION}");
                return Err(failure(INVALID_PARAMS, message));
            }
        }
        if !meta.is_some_and(|m| m[KEY_CAPABILITIES].is_object()) {
            let message = format!("_meta needs the object {KEY_CAPABILITIES}");
            return Err(failure(INVALID_PARAMS, message));
        }
        let mut result = match method {
            "server/discover" => json!({
                "supportedVersions": [VERSION],
                "capabilities": { "tools": {} },
                "instructions": self.tools.instructions(),
            }),
            _ => self.request(method, params)?,
        };
        if method != "tools/call" {
            result["ttlMs"] = json!(KEEP_MS);
            result["cacheScope"] = json!("private");
        }
        result["resultType"] = json!("complete");
        result["_meta"] = json!({ KEY_SERVER: info });
        Ok(result)
    }

    /// What is the same in all versions.
    fn request(&mut self, method: &str, params: &Map<String, Value>) -> Result<Value, Failure> {
        match method {
            "tools/list" => Ok(json!({ "tools": self.tools.list() })),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str);
                let name = name.ok_or_else(|| failure(INVALID_PARAMS, "name is missing"))?;
                let empty = Map::new();
                let arguments = match params.get("arguments") {
                    None => &empty,
                    Some(Value::Object(arguments)) => arguments,
                    Some(_) => {
                        return Err(failure(INVALID_PARAMS, "arguments has to be an object"));
                    }
                };
                let result = self.tools.call(name, arguments);
                let result = result
                    .ok_or_else(|| failure(INVALID_PARAMS, format!("Unknown tool: {name}")))?;
                Ok(match result {
                    Ok(content) => json!({ "content": content, "isError": false }),
                    Err(message) => json!({
                        "content": [{ "type": "text", "text": message }],
                        "isError": true,
                    }),
                })
            }
            _ => Err(failure(UNKNOWN_METHOD, format!("Unknown method: {method}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Reader, Region};
    use nsf_core::{Database, FormulaDocument as _, Locale, Timedate};
    use nsf_writer::{
        create_database, create_design, documents_from_json, import_documents, NewDesign, NewKind,
    };

    /// A directory with a database, removed at the end.
    struct Place(std::path::PathBuf);

    impl Place {
        fn new(name: &str) -> Self {
            let exe = std::env::current_exe().unwrap();
            let dir = exe.with_file_name(format!("nsf-lens-{name}-{}", std::process::id()));
            std::fs::create_dir_all(dir.join("inside")).unwrap();
            let now = Timedate::from_iso8601("2026-01-02T10:00:00Z").unwrap();
            let raw = create_database("Test", now).unwrap();
            let new = [
                NewDesign {
                    kind: NewKind::StyleSheet,
                    title: "a/b.css",
                    contents: b"a {\n  color: red;\n}\n",
                },
                NewDesign {
                    kind: NewKind::File,
                    title: "x.bin",
                    contents: &[0, 1, 2],
                },
            ];
            let db = Database::open(&raw).unwrap();
            let (raw, _) = create_design(&db, &new, &Locale::us(), now).unwrap();
            let json = r#"[{"Form": "A", "N": 1}, {"Form": "A", "N": 2}, {"Form": "B", "N": 3}]"#;
            let db = Database::open(&raw).unwrap();
            let documents = documents_from_json(json).unwrap();
            let raw = import_documents(&db, &documents, None, false, now).unwrap();
            std::fs::write(dir.join("inside/a.nsf"), &raw.bytes).unwrap();
            std::fs::write(dir.join("other.txt"), b"text").unwrap();
            Self(dir)
        }

        fn server(&self, write: bool) -> Server {
            self.server_for("", write)
        }

        fn server_for(&self, user: &str, write: bool) -> Server {
            let reader = Reader {
                region: Region::Us,
                user: user.to_owned(),
            };
            Server::new(Tools::new(&[self.0.join("inside")], reader, write).unwrap())
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn send(server: &mut Server, message: &Value) -> Value {
        let mut out = Vec::new();
        let line = format!("{message}\n");
        server.run(line.as_bytes(), &mut out).unwrap();
        serde_json::from_slice(&out).unwrap_or_default()
    }

    fn request(method: &str, mut params: Value) -> Value {
        params["_meta"] = json!({ KEY_VERSION: VERSION, KEY_CAPABILITIES: {} });
        json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params })
    }

    fn call(server: &mut Server, tool: &str, arguments: Value) -> (Value, bool) {
        let params = json!({ "name": tool, "arguments": arguments });
        let answer = send(server, &request("tools/call", params));
        let result = &answer["result"];
        (
            result["content"][0].clone(),
            result["isError"] == json!(true),
        )
    }

    #[test]
    fn requests_that_are_too_long_are_refused() {
        let place = Place::new("mcp-long");
        let next = format!("{}\n", request("tools/list", json!({})));
        // The second one just fits.
        let long = |size: usize| std::io::repeat(b' ').take(size as u64);
        let input = long(MAX_SIZE + 100_000)
            .chain(&b"\n"[..])
            .chain(long(MAX_SIZE - next.len() + 1))
            .chain(next.as_bytes());
        let mut out = Vec::new();
        let input = std::io::BufReader::new(input);
        place.server(false).run(input, &mut out).unwrap();
        let answers = String::from_utf8(out).unwrap();
        let answers: Vec<Value> = answers
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(answers.len(), 2);
        assert_eq!(answers[0]["id"], Value::Null);
        assert_eq!(answers[0]["error"]["code"], INVALID_REQUEST);
        assert!(answers[1]["result"]["tools"].is_array());
    }

    #[test]
    fn old_and_new_clients_are_answered() {
        let place = Place::new("mcp-versions");
        let mut server = place.server(false);
        let found = send(&mut server, &request("server/discover", json!({})));
        assert_eq!(found["result"]["supportedVersions"], json!([VERSION]));
        assert_eq!(found["result"]["resultType"], "complete");
        let tools = send(&mut server, &request("tools/list", json!({})));
        let tools = tools["result"]["tools"].as_array().unwrap().clone();
        assert_eq!(tools.len(), 9);
        assert!(tools.iter().all(|t| t["inputSchema"]["type"] == "object"));

        let code =
            |server: &mut Server, message: Value| send(server, &message)["error"]["code"].clone();
        let old = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
        assert_eq!(code(&mut server, old.clone()), INVALID_PARAMS);
        assert_eq!(code(&mut server, request("x", json!({}))), UNKNOWN_METHOD);
        assert_eq!(code(&mut server, json!([])), INVALID_REQUEST);
        let mut future = request("tools/list", json!({}));
        future["params"]["_meta"][KEY_VERSION] = json!("2100-01-01");
        assert_eq!(code(&mut server, future), UNSUPPORTED_VERSION);
        let notification = json!({ "jsonrpc": "2.0", "method": "notifications/cancelled" });
        assert_eq!(send(&mut server, &notification), Value::Null);

        let mut begin = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" });
        begin["params"] = json!({ "protocolVersion": "2025-03-26" });
        let begun = send(&mut server, &begin);
        assert_eq!(begun["result"]["protocolVersion"], "2025-03-26");
        begin["params"] = json!({ "protocolVersion": "1.0" });
        let begun = send(&mut server, &begin);
        assert_eq!(begun["result"]["protocolVersion"], OLD_VERSIONS[0]);
        let listed = send(&mut server, &old);
        assert_eq!(listed["result"]["tools"], json!(tools));
        assert_eq!(listed["result"]["resultType"], Value::Null);
    }

    #[test]
    fn tools_read_only_the_given_databases() {
        let place = Place::new("mcp-tools");
        let mut server = place.server(false);
        let mut text = |tool: &str, arguments: Value| {
            let (content, is_error) = call(&mut server, tool, arguments);
            (
                content["text"].as_str().unwrap_or_default().to_owned(),
                is_error,
            )
        };
        let (list, _) = text("list_databases", json!({}));
        assert!(list.starts_with("1 found\n\na.nsf\t"), "{list}");
        for wrong in ["../other.txt", "b.nsf", "", "inside"] {
            assert!(
                text("list_views", json!({ "database": wrong })).1,
                "{wrong}"
            );
        }
        let outside = place.0.join("other.txt");
        assert!(text("list_views", json!({ "database": outside })).1);
        assert!(text("list_views", json!({})).1);
        assert!(text("list_views", json!({ "database": "a.nsf", "x": 1 })).1);

        let (about, _) = text("describe_database", json!({ "database": "a.nsf" }));
        let about: Value = serde_json::from_str(&about).unwrap();
        assert_eq!(about["documents"], 3);
        assert_eq!(
            about["documents_by_form"][0],
            json!({ "form": "A", "documents": 2 })
        );

        let search = json!({
            "database": "a.nsf", "formula": "N > 1", "columns": ["N * 2"], "offset": 1, "limit": 1,
        });
        let (rows, _) = text("search_documents", search);
        assert!(
            rows.starts_with("2 found, these are 2 to 2\n\nNote\tN * 2\n0x"),
            "{rows}"
        );
        let line = rows.lines().last().unwrap();
        let (id, value) = line.split_once('\t').unwrap();
        assert_eq!(value, "6");
        let (document, _) = text("read_document", json!({ "database": "a.nsf", "id": id }));
        let document: Value = serde_json::from_str(&document).unwrap();
        assert_eq!(
            (&document["Form"], &document["N"]),
            (&json!("B"), &json!(3))
        );

        let (files, _) = text("list_design", json!({ "database": "a.nsf" }));
        assert!(
            files.contains("style-sheets/a/b.css\t20\ta/b.css\n"),
            "{files}"
        );
        let mut read = json!({ "database": "a.nsf", "path": "style-sheets/a/b.css" });
        assert_eq!(
            text("read_design_file", read.clone()).0,
            "a {\n  color: red;\n}\n"
        );
        read["limit"] = json!(1);
        let (part, _) = text("read_design_file", read);
        assert_eq!(part, "a {\n\n[3 lines in all, more with offset 1]\n");
        let search = json!({ "database": "a.nsf", "text": "COLOR" });
        let (lines, _) = text("search_design", search);
        assert_eq!(lines, "1 found\n\nstyle-sheets/a/b.css:2: color: red;\n");
        let binary = json!({ "database": "a.nsf", "path": "files/x.bin" });
        let (content, _) = call(&mut server, "read_design_file", binary);
        assert_eq!(content["resource"]["blob"], "AAEC");
    }

    #[test]
    fn only_working_copies_are_changed() {
        let place = Place::new("mcp-write");
        let file = |name: &str| std::fs::read(place.0.join("inside").join(name));
        let before = file("a.nsf").unwrap();
        // Without the option, there are no such tools.
        let params = json!({ "name": "create_working_copy", "arguments": { "database": "a.nsf" } });
        let request = request("tools/call", params);
        let answer = send(&mut place.server(false), &request);
        assert_eq!(answer["error"]["code"], INVALID_PARAMS);

        let mut server = place.server(true);
        let mut text = |tool: &str, arguments: Value| {
            let (content, is_error) = call(&mut server, tool, arguments);
            let text = content["text"].as_str().unwrap_or_default().to_owned();
            assert!(!text.contains("has an error"), "{text}");
            match is_error {
                true => Err(text),
                false => Ok(text),
            }
        };
        let css = "style-sheets/a/b.css";
        let write = |db: &str, path: &str, contents: &str, create: bool| json!({ "database": db, "path": path, "contents": contents, "create": create });
        assert!(text("write_design_file", write("a.nsf", css, "b {}", false)).is_err());
        let copy = json!({ "database": "a.nsf" });
        let created = text("create_working_copy", copy.clone());
        assert_eq!(created, Ok("created a.work.nsf".into()));
        assert!(text("create_working_copy", copy).is_err());

        let db = "a.work.nsf";
        text("write_design_file", write(db, css, "b {}", false)).unwrap();
        let read = |path: &str| json!({ "database": db, "path": path });
        assert_eq!(text("read_design_file", read(css)).unwrap(), "b {}");
        let mut binary = write(db, "files/x.bin", "/wAB", false);
        binary["base64"] = json!(true);
        text("write_design_file", binary.clone()).unwrap();
        binary["contents"] = json!("/w=B");
        assert!(text("write_design_file", binary).is_err());

        let agent = "agents/Mark.formula";
        assert!(text("write_design_file", write(db, agent, "@All", false)).is_err());
        assert!(text("write_design_file", write(db, agent, "@Al(", true)).is_err());
        let check = |path: &str, contents: &str| json!({ "database": db, "path": path, "contents": contents });
        let mut checked = |path, contents| text("check_design_file", check(path, contents));
        assert_eq!(checked(agent, "@All"), Ok("0 found\n\n".into()));
        let wrong = "1 found\n\n2:1-3: unknown function\n";
        assert_eq!(checked(agent, "\n@Al("), Ok(wrong.into()));
        assert_eq!(checked(css, "b {"), Ok("0 found\n\n".into()));
        assert!(checked("xpages/New.properties", "").is_err());
        assert_eq!(checked("xpages/New.xsp", "<"), Ok("0 found\n\n".into()));
        assert_eq!(
            checked("forms/New.txt", "title: New\n"),
            Ok("0 found\n\n".into())
        );
        let wrong = "1 found\n\n2:1-";
        let found = checked("forms/New.txt", "title: New\ncolour: red\n").unwrap();
        assert!(found.starts_with(wrong), "{found}");
        let script = "script-libraries/New.js";
        let wrong = "2:5-5: JavaScript: a name is expected here\n";
        let found = checked(script, "var a;\nvar 1;");
        assert_eq!(found, Ok(format!("1 found\n\n{wrong}")));
        // Notes would keep such a script, too.
        let made = text(
            "write_design_file",
            write(db, script, "var a;\nvar 1;", true),
        )
        .unwrap();
        assert!(made.contains(&format!("Note: {wrong}")), "{made}");
        let made = text("write_design_file", write(db, agent, "@All", true)).unwrap();
        assert!(
            made.starts_with("agents/Mark.formula was created\nNote: "),
            "{made}"
        );
        assert!(text("write_design_file", write(db, agent, "@All", true)).is_err());
        text("delete_design_element", read(agent)).unwrap();
        let include = "%INCLUDE \"names\"\nDim n As Long";
        let failed = text(
            "write_design_file",
            write(db, "script-libraries/More.lss", include, true),
        );
        assert!(failed
            .unwrap()
            .contains("\nNote: Files for %INCLUDE come from "));
        // LotusScript is compiled, and the answer says so if this fails.
        let library = "script-libraries/Tools.lss";
        let made = text(
            "write_design_file",
            write(db, library, "Dim n As Long", true),
        );
        assert_eq!(made, Ok(format!("{library} was created\n")));
        let failed = text(
            "write_design_file",
            write(db, library, "Dim n As Longer", false),
        );
        let failed = failed.unwrap();
        let start = format!("{library} was written\nNote: Tools, line 1 (Dim n As Longer): ");
        assert!(failed.starts_with(&start), "{failed}");
        assert!(failed.contains("\nNote: Notes has to compile"), "{failed}");
        assert!(text("read_design_file", read(agent)).is_err());

        let find = json!({ "database": db, "formula": "N = 3" });
        let id = |rows: String| {
            rows.lines()
                .last()
                .unwrap()
                .split('\t')
                .next()
                .unwrap()
                .to_owned()
        };
        let found = id(text("search_documents", find.clone()).unwrap());
        let one = json!({ "database": db, "id": found });
        let mut document: Value =
            serde_json::from_str(&text("read_document", one.clone()).unwrap()).unwrap();
        let documents = |list: Value| json!({ "database": db, "documents": list });
        let same = text("write_documents", documents(json!([document]))).unwrap();
        assert!(same.ends_with("has these values already\n"), "{same}");
        document["N"] = json!([4, 5]);
        let new = documents(json!([document, { "Form": "C", "N": 3 }]));
        let states = text("write_documents", new).unwrap();
        let states: Vec<_> = states.lines().map(|l| l.rsplit('\t').next()).collect();
        assert_eq!(states, [Some("changed"), Some("created")]);
        let changed = text("read_document", one).unwrap();
        assert!(
            changed.contains("4,") && changed.contains("\"Form\": \"B\""),
            "{changed}"
        );
        assert_ne!(id(text("search_documents", find).unwrap()), found);
        assert!(text("write_documents", documents(json!([{ "@unid": "1" }]))).is_err());
        assert!(text("write_documents", documents(json!({}))).is_err());

        assert_eq!(file("a.nsf").unwrap(), before);
        let names = std::fs::read_dir(place.0.join("inside")).unwrap();
        assert_eq!(names.count(), 2);
    }

    #[test]
    fn new_and_changed_elements_record_the_user() {
        let place = Place::new("mcp-user");
        let mut server = place.server_for("CN=Jane Doe/O=Acme", true);
        let mut run = |tool: &str, arguments: Value| {
            let (content, is_error) = call(&mut server, tool, arguments);
            assert!(!is_error, "{content}");
        };
        run("create_working_copy", json!({ "database": "a.nsf" }));
        let library = "script-libraries/Tools.lss";
        for (path, contents, create) in [
            ("forms/Contact.txt", "title: Contact\n", true),
            (library, "Dim n As Long", true),
            (library, "Dim n As Integer", false),
            ("style-sheets/a/b.css", "b {}", false),
        ] {
            let file = json!({ "database": "a.work.nsf", "path": path, "contents": contents, "create": create });
            run("write_design_file", file);
        }

        let raw = std::fs::read(place.0.join("inside/a.work.nsf")).unwrap();
        let db = Database::open(&raw).unwrap();
        let mut found = Vec::new();
        for note in &db.enumerate_notes().unwrap().notes {
            let Some(source) = db.design_source(note) else {
                continue;
            };
            let fields = db.formula_document(note);
            let users = fields.item("$UpdatedBy");
            let is_jane = users == Some(nsf_core::Value::text("CN=Jane Doe/O=Acme"));
            found.push((source.title, is_jane, fields.item("$Revisions").is_some()));
        }
        found.sort();
        let expected = [
            ("Contact", true, false),
            ("Tools", true, true),
            ("a/b.css", true, true),
            ("x.bin", false, false),
        ];
        assert_eq!(found, expected.map(|(t, u, r)| (t.to_owned(), u, r)));
    }
}
