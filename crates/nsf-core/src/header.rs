//! File header, DBINFO core and the `Information2` extension.

use crate::lmbcs::decode_lmbcs;
use crate::reader::{slice, u16_at, u32_at};
use crate::time::Timedate;
use crate::{Error, Result};

pub const FILE_HEADER_LEN: usize = 6;
pub const INFO2_OFFSET: u64 = 520;
pub const INFO2_LEN: usize = 124;
pub const MODERN_POSITION_UNIT: u64 = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct FileHeader {
    pub signature: [u8; 2],
    pub db_header_size: u32,
}

impl FileHeader {
    pub fn parse(file: &[u8]) -> Result<Self> {
        let head = slice(file, 0, FILE_HEADER_LEN, "file header")?;
        if head[0] != 0x1A || head[1] != 0x00 {
            return Err(Error::BadSignature {
                structure: "file header (LSIG)",
                offset: 0,
                expected: [0x1A, 0x00],
                found: [head[0], head[1]],
            });
        }
        let db_header_size = u32_at(head, 2);
        if !(64..=65_536).contains(&db_header_size) {
            return Err(Error::BadField {
                structure: "file header",
                offset: 2,
                field: "database header size",
                detail: format!("implausible value {db_header_size}"),
            });
        }
        Ok(Self {
            signature: [head[0], head[1]],
            db_header_size,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct DbHeader {
    pub file_header: FileHeader,
    pub ods: u32,
    pub database_id: Timedate,
    pub app_version: u16,
    pub non_data_rrv_position: u32,
    pub available_non_data_rrv_id: u32,
    pub available_non_data_rrv_count: u16,
    pub activity_log_offset: u32,
    pub bucket_modification: Timedate,
    pub database_class: u16,
    pub database_flags: u16,
    pub bdb_size: u32,
    pub bdb_position: u32,
    pub bdt_size: u16,
    pub bdt_position: u32,
    pub bdt_bitmaps: u16,
    pub data_rrv_position: u32,
    pub first_data_rrv_id: u32,
    pub available_data_rrv_id: u32,
    pub available_data_rrv_count: u16,
    pub rrv_bucket_size: u16,
    pub summary_bucket_size: u16,
    pub bitmap_size: u16,
    pub allocation_granularity: u16,
    pub extension_granularity: u32,
    pub file_size_256: u32,
}

/// Where the title begins, with the categories and the names of the templates
/// behind line ends. Unused bytes are 0.
const TITLE: std::ops::Range<usize> = 0xC8..0x148;
const REPLICA_ID: usize = 0xB4;

/// The title of the database.
pub(crate) fn title(file: &[u8]) -> String {
    let title = file.get(TITLE).unwrap_or_default();
    let end = title.iter().position(|b| matches!(b, 0 | b'\n' | b'\r'));
    decode_lmbcs(&title[..end.unwrap_or(title.len())])
}

/// The ID that all replicas of the database share.
pub(crate) fn replica_id(file: &[u8]) -> Option<Timedate> {
    Timedate::from_bytes(file.get(REPLICA_ID..REPLICA_ID + 8)?).ok()
}

impl DbHeader {
    pub fn parse(file: &[u8]) -> Result<Self> {
        let file_header = FileHeader::parse(file)?;
        let d = slice(
            file,
            FILE_HEADER_LEN as u64,
            128,
            "database header (DBINFO core)",
        )?;
        let ods = u32_at(d, 0);
        if ods == 0 {
            return Err(Error::BadField {
                structure: "DBINFO",
                offset: 6,
                field: "format version / ODS",
                detail: "zero".into(),
            });
        }
        Ok(Self {
            file_header,
            ods,
            database_id: Timedate::from_bytes(&d[4..12])?,
            app_version: u16_at(d, 12),
            non_data_rrv_position: u32_at(d, 14),
            available_non_data_rrv_id: u32_at(d, 18),
            available_non_data_rrv_count: u16_at(d, 22),
            activity_log_offset: u32_at(d, 24),
            bucket_modification: Timedate::from_bytes(&d[28..36])?,
            database_class: u16_at(d, 36),
            database_flags: u16_at(d, 38),
            bdb_size: u32_at(d, 40),
            bdb_position: u32_at(d, 44),
            bdt_size: u16_at(d, 48),
            bdt_position: u32_at(d, 50),
            bdt_bitmaps: u16_at(d, 54),
            data_rrv_position: u32_at(d, 56),
            first_data_rrv_id: u32_at(d, 60),
            available_data_rrv_id: u32_at(d, 64),
            available_data_rrv_count: u16_at(d, 68),
            rrv_bucket_size: u16_at(d, 70),
            summary_bucket_size: u16_at(d, 72),
            bitmap_size: u16_at(d, 74),
            allocation_granularity: u16_at(d, 76),
            extension_granularity: u32_at(d, 78),
            file_size_256: u32_at(d, 82),
        })
    }

    /// Pre-Notes 5 databases store many positions in bytes, not 256-byte pages.
    pub fn uses_byte_positions(&self) -> bool {
        self.ods < 41
    }

    pub fn position_bytes(&self, raw: u32) -> u64 {
        if self.uses_byte_positions() {
            u64::from(raw)
        } else {
            u64::from(raw) * MODERN_POSITION_UNIT
        }
    }

    /// Whether a program had the database open when it ended or the file was copied. The
    /// lists of used space can then be older than the notes.
    pub fn was_left_open(&self) -> bool {
        !self.uses_byte_positions() && self.database_flags & 0x0001 != 0
    }

    pub fn is_template(&self) -> bool {
        !self.uses_byte_positions() && self.database_flags & 0x0010 != 0
    }

    pub fn ods_label(&self) -> &'static str {
        match self.ods {
            20 => "Notes 4.x",
            41 => "Notes 5.x",
            43 => "Notes 6.x/7.x",
            48 => "Notes 8.x",
            51 => "Notes 8.5.x",
            52 => "Notes 9.x",
            53 => "Notes 10.x",
            55 => "Notes 12+/14.x (ODS 55)",
            _ => "unclassified ODS",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct SuperblockSlot {
    pub position_pages: u32,
    pub size_bytes: u32,
}

impl SuperblockSlot {
    pub fn byte_offset(&self) -> Option<u64> {
        if self.position_pages == 0 || self.size_bytes == 0 {
            None
        } else {
            Some(u64::from(self.position_pages) * MODERN_POSITION_UNIT)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct BdbSlot {
    pub size_bytes: u32,
    pub position_pages: u32,
}

impl BdbSlot {
    pub fn byte_offset(&self) -> Option<u64> {
        if self.position_pages == 0 || self.size_bytes == 0 {
            None
        } else {
            Some(u64::from(self.position_pages) * MODERN_POSITION_UNIT)
        }
    }
}

/// The 124-byte database information extension at file offset 520.
///
/// The last u32 is called `trailer` rather than given an invented meaning. In
/// the local corpus `0x81010000` occurs only on the two containers whose RRV
/// regions are opaque; that correlation is reported, not treated as a
/// documented encryption flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Info2 {
    pub last_fixup_time: Timedate,
    pub database_quota_limit: u32,
    pub database_quota_warn: u32,
    pub unknown_time_1: Timedate,
    pub unknown_time_2: Timedate,
    pub object_store_replica_id: Timedate,
    pub superblocks: [SuperblockSlot; 4],
    pub maximum_extension_granularity: u32,
    pub summary_bucket_granularity: u16,
    pub non_summary_bucket_granularity: u16,
    pub minimum_summary_bucket_size: u32,
    pub minimum_non_summary_bucket_size: u32,
    pub maximum_summary_bucket_size: u32,
    pub maximum_non_summary_bucket_size: u32,
    pub non_summary_append_size: u16,
    pub non_summary_append_factor: u16,
    pub summary_bucket_fill_factor: u16,
    pub non_summary_bucket_fill_factor: u16,
    pub bdbs: [BdbSlot; 2],
    /// Last four bytes of Info2. Meaning not established by the reference docs.
    pub trailer: u32,
}

impl Info2 {
    pub fn parse_at(file: &[u8]) -> Result<Self> {
        let b = slice(file, INFO2_OFFSET, INFO2_LEN, "Information2")?;
        Ok(Self {
            last_fixup_time: Timedate::from_bytes(&b[0..8])?,
            database_quota_limit: u32_at(b, 8),
            database_quota_warn: u32_at(b, 12),
            unknown_time_1: Timedate::from_bytes(&b[16..24])?,
            unknown_time_2: Timedate::from_bytes(&b[24..32])?,
            object_store_replica_id: Timedate::from_bytes(&b[32..40])?,
            superblocks: [
                SuperblockSlot {
                    position_pages: u32_at(b, 40),
                    size_bytes: u32_at(b, 44),
                },
                SuperblockSlot {
                    position_pages: u32_at(b, 48),
                    size_bytes: u32_at(b, 52),
                },
                SuperblockSlot {
                    position_pages: u32_at(b, 56),
                    size_bytes: u32_at(b, 60),
                },
                SuperblockSlot {
                    position_pages: u32_at(b, 64),
                    size_bytes: u32_at(b, 68),
                },
            ],
            maximum_extension_granularity: u32_at(b, 72),
            summary_bucket_granularity: u16_at(b, 76),
            non_summary_bucket_granularity: u16_at(b, 78),
            minimum_summary_bucket_size: u32_at(b, 80),
            minimum_non_summary_bucket_size: u32_at(b, 84),
            maximum_summary_bucket_size: u32_at(b, 88),
            maximum_non_summary_bucket_size: u32_at(b, 92),
            non_summary_append_size: u16_at(b, 96),
            non_summary_append_factor: u16_at(b, 98),
            summary_bucket_fill_factor: u16_at(b, 100),
            non_summary_bucket_fill_factor: u16_at(b, 102),
            bdbs: [
                BdbSlot {
                    size_bytes: u32_at(b, 104),
                    position_pages: u32_at(b, 108),
                },
                BdbSlot {
                    size_bytes: u32_at(b, 112),
                    position_pages: u32_at(b, 116),
                },
            ],
            trailer: u32_at(b, 120),
        })
    }
}
