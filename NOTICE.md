# NOTICE

NSF-Lens is an independent prototype for interoperability and forensics and is not affiliated with HCL or IBM.

Parts of the Rust parser in `crates/nsf-core` are derived from ideas, constants and algorithms of the following
Apache-2.0 project:

- Sherlock-Forensics/sherlock-nsf-parser, version 0.1.23,
  commit `5e3ee051e072d11f73677f2a65f35ed759aca5c3`,
  <https://github.com/Sherlock-Forensics/sherlock-nsf-parser>
  Copyright Sherlock Forensics. Licensed under the Apache License 2.0.
  The license is included in `LICENSE-APACHE`.

  The Huffman decoder for attachments follows `huff.rs` of that project, which in turn refers to `huff.c` from
  nsf2pst (MIT, github.com/rshi0212/nsf2pst).

The weights of characters in `crates/nsf-core/src/formula/unicode.txt` are derived from the Default Unicode Collation
Element Table of Unicode 13 and were changed where HCL Notes sorts in another way.
Copyright © 2020 Unicode, Inc. Licensed under the Unicode License V3, which is included in `LICENSE-UNICODE`.

The program `crates/nsf-writer/examples/write_design/XPagesBuild.java` calls the XPages runtime in the same way as
`DynamicXPageBean` of OpenNTF XPages Bazaar, <https://github.com/OpenNTF/XPages-Bazaar>, Apache License 2.0.

The following was read as an additional format reference:

- libyal/libnsfdb, commit `3072176db8aacd2535299f86e7b96bf6453b3d6b`,
  <https://github.com/libyal/libnsfdb>, LGPL-3.0-or-later.
  No source code of this project was used; its documentation served as a description of the NSF format.

The differences from and additions to the Sherlock baseline are described in `docs/validation.md` and
`docs/format-notes.md`. They include the detection of opaque containers, record windows based on slots,
the matching of non-summary and inline layouts, the recovery of item counts, the nibble layer, LMBCS, LZ1, MIME, the
command line program, the comparison tools and the writer.
