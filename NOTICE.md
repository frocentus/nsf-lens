# NOTICE

NSF-Lens ist ein unabhängiges Interoperabilitäts-/Forensik-Prototypprojekt und
nicht mit HCL oder IBM verbunden.

Teile des Rust-Parsers in `crates/nsf-core` leiten sich von Ideen, Konstanten und
Algorithmen des folgenden Apache-2.0-Projekts ab:

- Sherlock-Forensics/sherlock-nsf-parser, Version 0.1.23,
  Commit `5e3ee051e072d11f73677f2a65f35ed759aca5c3`,
  <https://github.com/Sherlock-Forensics/sherlock-nsf-parser>
  Copyright Sherlock Forensics. Lizenziert unter Apache License 2.0.
  Die Lizenz ist in `LICENSE-APACHE` enthalten.

  Der Huffman-Decoder für Dateianhänge folgt `huff.rs` dieses Projekts, das sich
  seinerseits auf `huff.c` aus nsf2pst (MIT, github.com/rshi0212/nsf2pst) beruft.

Als ergänzende Formatreferenz wurde gelesen:

- libyal/libnsfdb, Commit `3072176db8aacd2535299f86e7b96bf6453b3d6b`,
  <https://github.com/libyal/libnsfdb>, LGPL-3.0-or-later.
  Es wurde kein Quellcode dieses Projekts übernommen; die Dokumentation diente
  als Beschreibung des NSF-Formats.

Die Abweichungen und Erweiterungen gegenüber der Sherlock-Baseline (Opaque-
Container-Erkennung, Slot-basierte Recordfenster, Non-Summary-/Inline-
Layoutabgleich, Header-Itemanzahl-Rückgewinnung, CLI und Oracle-Werkzeuge) sind
in `docs/validation.md` und `PLAN.md` beschrieben.
