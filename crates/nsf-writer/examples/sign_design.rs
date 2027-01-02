//! Signs design elements with the Notes ID of the user, in a copy of a database,
//! and compiles their LotusScript.
//!
//! `sign_design <source.nsf> <new.nsf> notes=<Notes folder> [<option>]... [<name>]...`
//!
//! - `ini=<file>`: the `notes.ini` of the client, if it is not in its folder.
//! - `elements=all`: also renew signatures that are valid.
//! - `compile=new`: first compile the LotusScript without compiled code.
//!   `compile=all`: compile every element with LotusScript.
//! - `ask=no`: sign without asking first.
//!
//! An installed Notes client signs, through its C API and with the ID that it uses
//! at the moment. If the ID has a password, Notes asks for it; this program neither
//! asks for the password nor accepts it. Without names, all elements that have no
//! signature are signed, and those that were changed after they were signed.
//! The source is only read and an existing output file is never overwritten.

use std::io::Write as _;
use std::path::PathBuf;

use nsf_writer::signing::{sign_copy, Compile, Request};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut client = None;
    let mut ini = None;
    let mut all = false;
    let mut compile = Compile::No;
    let mut ask = true;
    let mut args = Vec::new();
    for arg in std::env::args().skip(1) {
        match arg.split_once('=') {
            Some(("notes", folder)) => client = Some(PathBuf::from(folder)),
            Some(("ini", file)) => ini = Some(PathBuf::from(file)),
            Some(("elements", "all")) => all = true,
            Some(("compile", "new")) => compile = Compile::New,
            Some(("compile", "all")) => compile = Compile::All,
            Some(("ask", "no")) => ask = false,
            _ => args.push(arg),
        }
    }
    let ([source, output, names @ ..], Some(client)) = (&args[..], client) else {
        return Err(
            "usage: sign_design <source> <new file> notes=<Notes folder> \
                    [ini=<notes.ini>] [elements=all] [compile=new|all] [ask=no] \
                    [<name>]..."
                .into(),
        );
    };
    let request = Request {
        client: &client,
        ini,
        all,
        compile,
        keep_errors: false,
        names,
    };
    let output: PathBuf = std::env::current_dir()?.join(output).components().collect();
    let mut confirm = |count| !ask || confirmed(&format!("Sign these {count} element(s)?"));
    let mut say = |line: &str| println!("{line}");
    let count = sign_copy(
        &std::fs::read(source)?,
        &output,
        &request,
        &mut say,
        &mut confirm,
    )?;
    if count > 0 {
        println!("{count} element(s) signed: {}", output.display());
    }
    Ok(())
}

fn confirmed(question: &str) -> bool {
    print!("{question} (y/n) ");
    let mut answer = String::new();
    let asked = std::io::stdout().flush();
    let read = asked.and_then(|()| std::io::stdin().read_line(&mut answer));
    read.is_ok() && answer.trim().eq_ignore_ascii_case("y")
}
