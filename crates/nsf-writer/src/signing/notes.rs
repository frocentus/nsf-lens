//! The few functions of the C API of Notes that signing needs, loaded from an
//! installed client at run time.

use std::ffi::{c_char, c_void, CStr, CString, OsStr};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{null, null_mut};

use nsf_core::{decode_lmbcs, encode_lmbcs};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Status = u16;

/// `ERR_NOTE_NOT_SIGNED`
const NOT_SIGNED: Status = 0x0259;
/// "Document has been modified or corrupted since signed!"
const MODIFIED: Status = 0x025B;
/// The other bits say where an error comes from and if it was shown.
const ERROR_MASK: Status = 0x3FFF;

/// Lists with one value are opened as lists, as the client does.
const OPEN_EXPAND: u16 = 0x0004;
/// `UPDATE_NOCOMMIT`: the database is written when it is closed.
const NO_COMMIT: u16 = 0x0004;
const LOAD_WITH_ALTERED_SEARCH_PATH: u32 = 0x0008;
/// `MAXUSERNAME` is 256.
const NAME_LEN: usize = 257;

extern "system" {
    fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
}

/// What Notes says about the signature of an element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signature {
    None,
    /// The element was changed after it was signed.
    Broken,
    Valid(String),
    /// For instance if the client does not know the certifier.
    Unknown(String),
}

/// How an element is opened to sign it, so that Notes finds the signature valid
/// both when it opens lists with one value as such, and when it does not.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Plain,
    Expanded,
}

pub struct Notes {
    init: extern "system" fn(i32, *const *const c_char) -> Status,
    term: extern "system" fn(),
    load_string: extern "system" fn(u32, Status, *mut u8, u16) -> u16,
    user_name: extern "system" fn(*mut u8) -> Status,
    db_open: extern "system" fn(*const c_char, *mut u32) -> Status,
    db_close: extern "system" fn(u32) -> Status,
    note_open: extern "system" fn(u32, u32, u16, *mut u32) -> Status,
    note_close: extern "system" fn(u32) -> Status,
    note_sign: extern "system" fn(u32) -> Status,
    note_contract: extern "system" fn(u32) -> Status,
    note_update: extern "system" fn(u32, u16) -> Status,
    #[allow(clippy::type_complexity)]
    note_verify: extern "system" fn(u32, *const c_char, *mut u32, *mut u8, *mut u8) -> Status,
    note_compile: extern "system" fn(u32, u32, u32, ErrorProc, *mut c_void) -> Status,
}

/// Gets the errors of the compiler, and the pointer that was passed with it.
type ErrorProc = extern "system" fn(*const CompileError, *mut c_void) -> Status;

#[repr(C)]
struct CompileError {
    version: u16,
    line: u16,
    text: *const c_char,
    file: *const c_char,
}

extern "system" fn add_error(error: *const CompileError, errors: *mut c_void) -> Status {
    // SAFETY: Notes passes a valid structure whose texts end with a zero or are
    // null, and the pointer that `compile` gave it.
    unsafe {
        let text = |text: *const c_char| match text.is_null() {
            true => String::new(),
            false => decode_lmbcs(CStr::from_ptr(text).to_bytes()),
        };
        let error = &*error;
        let mut message = format!("line {}: {}", error.line, text(error.text));
        let file = text(error.file);
        if !file.is_empty() {
            message += &format!(" ({file})");
        }
        (*errors.cast::<Vec<String>>()).push(message);
    }
    0
}

/// Looks up a function of the library with the type of the field.
macro_rules! function {
    ($module:expr, $name:literal) => {{
        let name = CString::new($name)?;
        // SAFETY: the module is loaded and the name ends with a zero.
        let address = unsafe { GetProcAddress($module, name.as_ptr()) };
        if address.is_null() {
            return Err(concat!("nnotes.dll has no function ", $name).into());
        }
        // SAFETY: the types of the fields are those of the C API.
        #[allow(clippy::missing_transmute_annotations)]
        unsafe {
            std::mem::transmute(address)
        }
    }};
}

impl Notes {
    /// Starts Notes inside of this program, with the settings file `ini`.
    pub fn start(folder: &Path, ini: &Path) -> Result<Self> {
        // The library finds its other files through the path.
        let mut path = folder.as_os_str().to_owned();
        if let Some(old) = std::env::var_os("PATH") {
            path.push(";");
            path.push(old);
        }
        std::env::set_var("PATH", path);

        let library = folder.join("nnotes.dll");
        let name: Vec<u16> = library.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: the name ends with a zero.
        let module =
            unsafe { LoadLibraryExW(name.as_ptr(), null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH) };
        if module.is_null() {
            let reason = std::io::Error::last_os_error();
            return Err(format!(
                "{} cannot be loaded: {reason} (this program and Notes must both have \
                 {} bits)",
                library.display(),
                usize::BITS
            )
            .into());
        }
        let notes = Self {
            init: function!(module, "NotesInitExtended"),
            term: function!(module, "NotesTerm"),
            load_string: function!(module, "OSLoadString"),
            user_name: function!(module, "SECKFMGetUserName"),
            db_open: function!(module, "NSFDbOpen"),
            db_close: function!(module, "NSFDbClose"),
            note_open: function!(module, "NSFNoteOpen"),
            note_close: function!(module, "NSFNoteClose"),
            note_sign: function!(module, "NSFNoteSign"),
            note_contract: function!(module, "NSFNoteContract"),
            note_update: function!(module, "NSFNoteUpdate"),
            note_verify: function!(module, "NSFNoteVerifySignature"),
            note_compile: function!(module, "NSFNoteLSCompileExt"),
        };
        let mut setting = std::ffi::OsString::from("=");
        setting.push(ini);
        let args = [native(folder.as_os_str())?, native(&setting)?];
        let pointers = [args[0].as_ptr(), args[1].as_ptr(), null()];
        let status = (notes.init)(2, pointers.as_ptr());
        if status != 0 {
            // Without a running Notes there is no text for the error.
            std::mem::forget(notes);
            return Err(format!(
                "Notes does not start (NotesInitExtended: 0x{status:04X}). Is {} the right \
                 file, and may this program write to the folders of Notes and to {}?",
                ini.display(),
                std::env::temp_dir().display()
            )
            .into());
        }
        Ok(notes)
    }

    /// The owner of the ID that Notes uses.
    pub fn user(&self) -> Result<String> {
        let mut name = [0; NAME_LEN];
        self.check((self.user_name)(name.as_mut_ptr()))?;
        Ok(text(&name))
    }

    pub fn open(&self, path: &Path) -> Result<OpenDatabase<'_>> {
        let path = path.to_str().ok_or("the path has invalid characters")?;
        let path = CString::new(encode_lmbcs(path))?;
        let mut handle = 0;
        self.check((self.db_open)(path.as_ptr(), &mut handle))?;
        Ok(OpenDatabase {
            notes: self,
            handle,
        })
    }

    fn check(&self, status: Status) -> Result<()> {
        match status & ERROR_MASK {
            0 => Ok(()),
            error => Err(self.message(error).into()),
        }
    }

    fn message(&self, error: Status) -> String {
        let mut buffer = [0; 512];
        let len = (self.load_string)(0, error, buffer.as_mut_ptr(), 511);
        let text = decode_lmbcs(&buffer[..usize::from(len).min(511)]);
        format!("{} (0x{error:04X})", text.trim())
    }
}

impl Drop for Notes {
    fn drop(&mut self) {
        (self.term)();
    }
}

pub struct OpenDatabase<'a> {
    notes: &'a Notes,
    handle: u32,
}

impl OpenDatabase<'_> {
    /// Compiles the LotusScript of an element. The lines in the errors count
    /// from the start of a part of the script, with one line in front of it.
    pub fn compile(&self, note_id: u32) -> Result<()> {
        let notes = self.notes;
        let note = self.note(note_id, Mode::Plain)?;
        let mut errors: Vec<String> = Vec::new();
        let context = std::ptr::addr_of_mut!(errors).cast();
        let status = (notes.note_compile)(self.handle, note.handle, 0, add_error, context);
        if errors.is_empty() {
            notes.check(status)?;
        }
        // The caller decides whether scripts with errors matter.
        notes.check((notes.note_update)(note.handle, NO_COMMIT))?;
        match errors.is_empty() {
            true => Ok(()),
            false => Err(errors.join("; ").into()),
        }
    }

    pub fn sign(&self, note_id: u32, mode: Mode) -> Result<()> {
        let notes = self.notes;
        let note = self.note(note_id, mode)?;
        notes.check((notes.note_sign)(note.handle))?;
        if mode == Mode::Expanded {
            notes.check((notes.note_contract)(note.handle))?;
        }
        notes.check((notes.note_update)(note.handle, NO_COMMIT))
    }

    pub fn signature(&self, note_id: u32, mode: Mode) -> Result<Signature> {
        let note = self.note(note_id, mode)?;
        let mut signer = [0; NAME_LEN];
        let mut certifier = [0; NAME_LEN];
        let mut time = [0; 2];
        let status = (self.notes.note_verify)(
            note.handle,
            null(),
            time.as_mut_ptr(),
            signer.as_mut_ptr(),
            certifier.as_mut_ptr(),
        );
        Ok(match status & ERROR_MASK {
            0 => Signature::Valid(text(&signer)),
            NOT_SIGNED => Signature::None,
            MODIFIED => Signature::Broken,
            error => Signature::Unknown(self.notes.message(error)),
        })
    }

    /// Closes the database, so that all changes are in the file.
    pub fn close(self) -> Result<()> {
        let status = (self.notes.db_close)(self.handle);
        let notes = self.notes;
        std::mem::forget(self);
        notes.check(status)
    }

    fn note(&self, note_id: u32, mode: Mode) -> Result<OpenNote<'_>> {
        let flags = match mode {
            Mode::Plain => 0,
            Mode::Expanded => OPEN_EXPAND,
        };
        let mut handle = 0;
        let status = (self.notes.note_open)(self.handle, note_id, flags, &mut handle);
        self.notes.check(status)?;
        Ok(OpenNote {
            notes: self.notes,
            handle,
        })
    }
}

impl Drop for OpenDatabase<'_> {
    fn drop(&mut self) {
        (self.notes.db_close)(self.handle);
    }
}

struct OpenNote<'a> {
    notes: &'a Notes,
    handle: u32,
}

impl Drop for OpenNote<'_> {
    fn drop(&mut self) {
        (self.notes.note_close)(self.handle);
    }
}

fn text(buffer: &[u8]) -> String {
    let len = buffer.iter().position(|&b| b == 0).unwrap_or(buffer.len());
    decode_lmbcs(&buffer[..len])
}

/// An argument of the start. Its character set is that of the system, so only
/// ASCII is safe.
fn native(text: &OsStr) -> Result<CString> {
    match text.to_str() {
        Some(text) if text.is_ascii() => Ok(CString::new(text)?),
        _ => Err(format!(
            "{}: only ASCII characters can be passed to Notes",
            text.to_string_lossy()
        )
        .into()),
    }
}
