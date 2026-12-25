//! Bucket Descriptor Block and Unique Name Key table.

use crate::cx::decompress_cx_chain;
use crate::item::{field_kind, FieldKind};
use crate::lmbcs::decode_lmbcs;
use crate::reader::{slice, u16_at, u32_at};
use crate::{Error, Result};

const HEADER_LEN: usize = 66;
const FOOTER_LEN: usize = 12;
const RRV_DESCRIPTOR_LEN: usize = 8;
const UNK_ENTRY_LEN: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RrvBucketKind {
    Data,
    NonData,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct RrvBucketDescriptor {
    pub kind: RrvBucketKind,
    pub file_offset: u64,
    pub initial_rrv_identifier: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Bdb {
    pub write_count: u32,
    pub rrv_buckets: Vec<RrvBucketDescriptor>,
    pub unk_names: Vec<String>,
    pub unk_type_bytes: Vec<u8>,
    pub unk_class_bytes: Vec<u8>,
}

impl Bdb {
    pub fn name(&self, id: u16) -> Option<&str> {
        self.unk_names.get(usize::from(id)).map(String::as_str)
    }

    /// The type of items with this name that do not have one of their own.
    pub fn type_word(&self, id: u16) -> Option<u16> {
        let class = *self.unk_class_bytes.get(usize::from(id))?;
        let ty = *self.unk_type_bytes.get(usize::from(id))?;
        Some(u16::from_be_bytes([class, ty]))
    }

    pub fn field_kind(&self, id: u16) -> FieldKind {
        let class = self.unk_class_bytes.get(usize::from(id)).copied();
        let ty = self.unk_type_bytes.get(usize::from(id)).copied();
        match (class, ty) {
            (Some(c), Some(t)) => field_kind(c, t),
            _ => FieldKind::Unknown,
        }
    }

    /// Modern ODS BDB: 66-byte header, CX-compressed chain, 12-byte footer.
    pub fn parse_modern(file: &[u8], offset: u64, available_size: u32) -> Result<Self> {
        let h = slice(file, offset, HEADER_LEN, "BDB header")?;
        if h[0..2] != [0x01, 0x00] {
            return Err(Error::BadSignature {
                structure: "BDB",
                offset,
                expected: [0x01, 0x00],
                found: [h[0], h[1]],
            });
        }
        let version = u16_at(h, 2);
        if version != 2 {
            return Err(Error::Unsupported {
                what: "BDB version",
                detail: format!("{version}"),
            });
        }
        let compression_type = u16_at(h, 4);
        if compression_type != 1 {
            return Err(Error::Unsupported {
                what: "BDB compression",
                detail: format!("type {compression_type}"),
            });
        }
        let uncompressed_size = u32_at(h, 6) as usize;
        let write_count = u32_at(h, 10);
        let stored_size = u32_at(h, 14) as usize;
        let n_unk = u32_at(h, 26) as usize;
        let text_blocks = u32_at(h, 30) as usize;
        let unk_text_size = u32_at(h, 34) as usize;
        let n_rrv = u32_at(h, 38) as usize;
        if stored_size > available_size as usize {
            return Err(Error::BadField {
                structure: "BDB",
                offset,
                field: "stored size",
                detail: format!("{stored_size} exceeds slot size {available_size}"),
            });
        }
        if stored_size < HEADER_LEN + FOOTER_LEN + 4 {
            return Err(Error::BadField {
                structure: "BDB",
                offset,
                field: "stored size",
                detail: format!("{stored_size} too small for a compressed body"),
            });
        }
        let body_len = stored_size - HEADER_LEN - FOOTER_LEN;
        let compressed = slice(file, offset + HEADER_LEN as u64, body_len, "BDB body")?;
        let body = decompress_cx_chain(compressed, uncompressed_size)?;

        let descriptors_len =
            n_rrv
                .checked_mul(RRV_DESCRIPTOR_LEN)
                .ok_or_else(|| Error::BadField {
                    structure: "BDB",
                    offset,
                    field: "number of RRV descriptors",
                    detail: "multiplication overflow".into(),
                })?;
        if body.len() < descriptors_len {
            return Err(Error::TooShort {
                structure: "BDB descriptor table",
                offset,
                needed: descriptors_len,
                available: body.len(),
            });
        }
        let mut rrv_buckets = Vec::with_capacity(n_rrv.min(1 << 16));
        for i in 0..n_rrv {
            let p = i * RRV_DESCRIPTOR_LEN;
            let raw = u32_at(&body, p);
            let initial_rrv_identifier = u32_at(&body, p + 4);
            rrv_buckets.push(RrvBucketDescriptor {
                kind: if raw & 1 != 0 {
                    RrvBucketKind::NonData
                } else {
                    RrvBucketKind::Data
                },
                file_offset: u64::from(raw & 0xFFFF_FFFE) << 8,
                initial_rrv_identifier,
            });
        }

        let unk_table_start = descriptors_len;
        let unk_table_len = n_unk
            .checked_mul(UNK_ENTRY_LEN)
            .ok_or_else(|| Error::BadField {
                structure: "BDB",
                offset,
                field: "UNK count",
                detail: "multiplication overflow".into(),
            })?;
        let text_start =
            unk_table_start
                .checked_add(unk_table_len)
                .ok_or_else(|| Error::BadField {
                    structure: "BDB",
                    offset,
                    field: "UNK text offset",
                    detail: "overflow".into(),
                })?;
        // `unk_text_size` counts the name bytes only. The sizes of the blocks
        // the text is divided into come first and are not included. There is
        // one block unless the names are longer than about 64 KB.
        let text_payload_start = text_start.saturating_add(text_blocks.saturating_mul(4));
        let text_end = text_payload_start
            .saturating_add(unk_text_size)
            .min(body.len());
        let text = if text_payload_start <= text_end {
            &body[text_payload_start..text_end]
        } else {
            &[][..]
        };

        let mut unk_names = Vec::with_capacity(n_unk.min(1 << 16));
        let mut unk_type_bytes = Vec::with_capacity(n_unk.min(1 << 16));
        let mut unk_class_bytes = Vec::with_capacity(n_unk.min(1 << 16));
        for i in 0..n_unk {
            let p = unk_table_start + i * UNK_ENTRY_LEN;
            let Some(e) = body.get(p..p + UNK_ENTRY_LEN) else {
                break;
            };
            let off = u32_at(e, 0) as usize;
            let len = u16_at(e, 4) as usize;
            let name = off
                .checked_add(len)
                .and_then(|end| text.get(off..end))
                .map(decode_lmbcs)
                .unwrap_or_default();
            unk_names.push(name);
            unk_type_bytes.push(e[6]);
            unk_class_bytes.push(e[7]);
        }
        Ok(Self {
            write_count,
            rrv_buckets,
            unk_names,
            unk_type_bytes,
            unk_class_bytes,
        })
    }

    /// Pre-Notes 5 BDB: uncompressed, at the byte offset in DBINFO.
    ///
    /// Header: signature/version (4 bytes), summary descriptor count, UNK count,
    /// RRV descriptor count (all u16), used byte count (u16), 18 bytes unknown.
    /// Then RRV descriptors (`position:u32`, `initial_id:u32`), summary
    /// descriptors (12 bytes), UNK entries (`text_offset:u16`, `len:u16`,
    /// `type:u8`, `class:u8`, 2 unused), then packed name text.
    pub fn parse_legacy(file: &[u8], offset: u64, available_size: u32) -> Result<Self> {
        const H: usize = 32;
        let block = slice(file, offset, available_size as usize, "legacy BDB")?;
        if block.len() < H || block[0..2] != [0x01, 0x00] {
            return Err(Error::BadSignature {
                structure: "legacy BDB",
                offset,
                expected: [0x01, 0x00],
                found: [
                    block.first().copied().unwrap_or(0),
                    block.get(1).copied().unwrap_or(0),
                ],
            });
        }
        let n_summary = usize::from(u16_at(block, 6));
        let n_unk = usize::from(u16_at(block, 8));
        let n_rrv = usize::from(u16_at(block, 10));
        let used = usize::from(u16_at(block, 12));
        let rrv_start = H;
        let summary_start = rrv_start + n_rrv * RRV_DESCRIPTOR_LEN;
        let unk_start = summary_start + n_summary * 12;
        let text_start = unk_start + n_unk * 8;
        if used > block.len() || text_start > used {
            return Err(Error::BadField {
                structure: "legacy BDB",
                offset,
                field: "table sizes",
                detail: "counts do not fit the used block".into(),
            });
        }
        let mut rrv_buckets = Vec::with_capacity(n_rrv);
        for i in 0..n_rrv {
            let p = rrv_start + i * RRV_DESCRIPTOR_LEN;
            let raw = u32_at(block, p);
            rrv_buckets.push(RrvBucketDescriptor {
                kind: if raw & 1 != 0 {
                    RrvBucketKind::NonData
                } else {
                    RrvBucketKind::Data
                },
                file_offset: u64::from(raw & 0xFFFF_FFFE),
                initial_rrv_identifier: u32_at(block, p + 4),
            });
        }
        let text = &block[text_start..used];
        let mut unk_names = Vec::with_capacity(n_unk);
        let mut unk_type_bytes = Vec::with_capacity(n_unk);
        let mut unk_class_bytes = Vec::with_capacity(n_unk);
        for i in 0..n_unk {
            let p = unk_start + i * 8;
            let off = usize::from(u16_at(block, p));
            let len = usize::from(u16_at(block, p + 2));
            let name = off
                .checked_add(len)
                .and_then(|end| text.get(off..end))
                .map(decode_lmbcs)
                .unwrap_or_default();
            unk_names.push(name);
            unk_type_bytes.push(block[p + 4]);
            unk_class_bytes.push(block[p + 5]);
        }
        Ok(Self {
            write_count: 0,
            rrv_buckets,
            unk_names,
            unk_type_bytes,
            unk_class_bytes,
        })
    }
}
