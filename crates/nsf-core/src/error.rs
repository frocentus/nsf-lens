use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

/// Parse failures carry the structure that failed and, where useful, its offset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    TooShort {
        structure: &'static str,
        offset: u64,
        needed: usize,
        available: usize,
    },
    OutOfBounds {
        structure: &'static str,
        offset: u64,
        length: u64,
        file_len: usize,
    },
    BadSignature {
        structure: &'static str,
        offset: u64,
        expected: [u8; 2],
        found: [u8; 2],
    },
    BadField {
        structure: &'static str,
        offset: u64,
        field: &'static str,
        detail: String,
    },
    Unsupported {
        what: &'static str,
        detail: String,
    },
    Compression {
        structure: &'static str,
        detail: String,
    },
    InvalidTimedate {
        offset: u64,
    },
}

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Error::TooShort { .. } => "too_short",
            Error::OutOfBounds { .. } => "out_of_bounds",
            Error::BadSignature { .. } => "bad_signature",
            Error::BadField { .. } => "bad_field",
            Error::Unsupported { .. } => "unsupported",
            Error::Compression { .. } => "compression",
            Error::InvalidTimedate { .. } => "invalid_timedate",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::TooShort {
                structure,
                offset,
                needed,
                available,
            } => write!(
                f,
                "{structure} at 0x{offset:X}: need {needed} bytes, only {available} available"
            ),
            Error::OutOfBounds {
                structure,
                offset,
                length,
                file_len,
            } => write!(
                f,
                "{structure} at 0x{offset:X} (+{length} bytes) exceeds file size {file_len}"
            ),
            Error::BadSignature {
                structure,
                offset,
                expected,
                found,
            } => write!(
                f,
                "{structure} at 0x{offset:X}: expected {:02X} {:02X}, found {:02X} {:02X}",
                expected[0], expected[1], found[0], found[1]
            ),
            Error::BadField {
                structure,
                offset,
                field,
                detail,
            } => write!(f, "{structure}@{offset:#X}: bad {field}: {detail}"),
            Error::Unsupported { what, detail } => write!(f, "unsupported {what}: {detail}"),
            Error::Compression { structure, detail } => {
                write!(f, "decompression failed for {structure}: {detail}")
            }
            Error::InvalidTimedate { offset } => write!(f, "invalid TIMEDATE at 0x{offset:X}"),
        }
    }
}

impl std::error::Error for Error {}
