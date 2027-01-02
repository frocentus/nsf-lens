//! Signs design elements with the Notes ID of the user, in a copy of a database, and
//! compiles their LotusScript.
//!
//! An installed Notes client signs, through its C API and with the ID that it uses at the
//! moment. If the ID has a password, Notes asks for it; this library neither asks for the
//! password nor accepts it.

#[cfg(windows)]
mod client;
#[cfg(windows)]
mod notes;

use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// What to sign, and with which Notes client.
pub struct Request<'a> {
    /// The program directory of the client.
    pub client: &'a Path,
    /// Its `notes.ini`, if it is not where Notes has it by default.
    pub ini: Option<PathBuf>,
    /// Also renew signatures that are valid.
    pub all: bool,
    pub compile: Compile,
    /// Also sign if there is LotusScript that Notes cannot compile.
    pub keep_errors: bool,
    /// Names or aliases of the elements. Without them, those without a signature are signed,
    /// and those that were changed after they were signed.
    pub names: &'a [String],
}

/// Which LotusScript to compile before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compile {
    No,
    /// What has no compiled code.
    New,
    All,
}

/// The `notes.ini` of a client: in its program directory, or, if it was installed for
/// several users, in the data directory of this user.
#[cfg_attr(not(windows), allow(dead_code))]
fn settings(client: &Path, own: Option<PathBuf>) -> Option<PathBuf> {
    let local = own.map(|own| own.join("HCL/Notes/Data"));
    let folders = [Some(client.to_owned()), local].into_iter().flatten();
    let mut files = folders.map(|folder| folder.join("notes.ini"));
    files.find(|file| file.is_file())
}

/// Writes a signed copy of a database into the new file `output`, which is an absolute path.
/// Returns how many elements were signed; if there are none, there is no file.
///
/// `say` gets the lines that tell what happens. `confirm` gets the number of elements, and
/// decides whether they are signed.
#[cfg(windows)]
pub fn sign_copy(
    image: &[u8],
    output: &Path,
    request: &Request<'_>,
    say: &mut dyn FnMut(&str),
    confirm: &mut dyn FnMut(usize) -> bool,
) -> Result<usize> {
    client::sign_copy(image, output, request, say, confirm)
}

/// Only Windows has a Notes client whose C API this library knows.
#[cfg(not(windows))]
pub fn sign_copy(
    _image: &[u8],
    _output: &Path,
    _request: &Request<'_>,
    _say: &mut dyn FnMut(&str),
    _confirm: &mut dyn FnMut(usize) -> bool,
) -> Result<usize> {
    Err("signing needs Windows with an installed Notes client".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_settings_of_the_client() {
        let folder = std::env::temp_dir().join(format!("nsf-settings-{}", std::process::id()));
        let (client, own) = (folder.join("client"), folder.join("own"));
        let data = own.join("HCL/Notes/Data");
        std::fs::create_dir_all(&client).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let find = || settings(&client, Some(own.clone()));
        let none = find();
        std::fs::write(data.join("notes.ini"), "[Notes]").unwrap();
        let several = find();
        std::fs::write(client.join("notes.ini"), "[Notes]").unwrap();
        let single = find();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(none, None);
        assert_eq!(several, Some(data.join("notes.ini")));
        assert_eq!(single, Some(client.join("notes.ini")));
    }
}
