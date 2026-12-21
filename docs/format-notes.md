# Formatnotizen (aus Doku und Messungen)

Diese Notizen fassen die Strukturen zusammen, die `nsf-core` implementiert. Sie
ersetzen weder die libnsfdb-Dokumentation noch die Notes-C-API. Empirische
Konstanten sind als solche markiert.

## Datei- und Datenbankkopf

- Datei-Header: 6 Byte; LSIG `1A 00`, danach `db_header_size: u32` (lokal 768,
  1024 oder 2048 Byte – unabhängig von der ODS).
- DBINFO beginnt bei Datei-Offset 6. `format_version`/ODS: `u32` bei DBINFO+0.
  ODS 20 nutzt Byte-Positionen und das Legacy-Layout; ODS ≥ 41 nutzt überwiegend
  256-Byte-Seitenpositionen.
- Wichtige DBINFO-Felder (Offsets relativ DBINFO): `non_data_rrv_position` +14,
  `database_class` +36, `database_flags` +38, `bdb_size` +40, `bdb_position` +44,
  `data_rrv_position` +56, `rrv_bucket_size` +70, `summary_bucket_size` +72,
  `file_size_256` +82. In ODS 55 kann `bdb_position` 0 sein; die gültigen
  BDB-Positionen stehen dann in Information2.
- Information2 liegt bei den geprüften modernen Dateien (auch mit 2048-Byte-
  Header) bei Datei-Offset 520, Länge 124. Enthält vier Superblock- und zwei
  BDB-Slots (`position` in 256-Byte-Einheiten, `size` in Byte). Die genaue
  Bedeutung des letzten u32 ist unbekannt; im Code `trailer`.

## Superblock, BDB und RRV

- Superblock-Header: 100 Byte, Signatur `0E 00`, `declared_size` bei +64,
  `uncompressed_size` +10, `compression_type` +68, `summary_descriptor_pages` +70,
  `number_of_summary_buckets` +14, `write_count` +60. Footer: 12 Byte. Die
  Nutzlast ist eine Folge length-prefixierter CX-Segmente.
- Vier Superblock-Slots werden in Information2 genannt; nicht initialisierte
  Slots sind leer oder mit `AA` gefüllt. Die frischeste Kopie wird über
  (Julian Day, Centiseconds) des TIMEDATE gewählt.
- CX ist ein bitorientierter LZ77-Variant (LSB-first, 3-Bit-Modus, Literal- und
  Backreference-Tokens, `run`-kodierte Längen/Offsets, Endemarke Länge ≥ `0x102`).
  Der Superblock-Body kann aus mehreren CX-Segmenten bestehen; im Body folgt
  jedem Segment `u32` Länge voraus.
- BDB (modern): Header 66 Byte, Signatur `01 00`, Version 2, Compression 1 (CX),
  `uncompressed_size` +6, `write_count` +10, `stored_size` +14, UNK-Anzahl +26,
  UNK-Textgröße +34, RRV-Deskriptor-Anzahl +38; Footer 12 Byte. Der dekomprimierte
  Body beginnt mit den RRV-Deskriptoren (`u32 file_position | type_flag`,
  `u32 initial_rrv_identifier`), danach UNK-Tabelle und -Text.
- UNK-Eintrag (modern): 10 Byte, Textoffset `u32`, Länge `u16`, Typ- und Klassenbyte
  bei +6/+7. Daraus werden Feldname und `FieldKind` abgeleitet.
- RRV-Bucket: Signatur `06`, Header-Größe `0x20`, Initial-ID bei +6; danach
  8-Byte-Einträge. Bit 31 clear: direkte Dateiposition in Seiten (leer: 0 oder
  `0x7FFFFFFF`). Bit 31 set: Bucket-Index in den unteren 24 Bit, Slot in den
  unteren 11 Bit des zweiten Wortes; Non-Summary-Bits sind aufgeteilt. Leere
  Bucket-Indizes: 0 oder `0xFFFFFF`. Die ID eines Eintrags ist
  `initial_id + index*4` (wrapping).
- ODS 20: BDB am DBINFO-Byteoffset, 32-Byte-Header; RRV-Buckets 10-Byte-Header
  mit `previous_bucket_position` (Byteoffset), Einträge sind direkte Byteoffsets
  von Notes. Die Buckets bilden rückwärts verkettete Listen.

## Summary-Bucket-Karte

Die Karte liegt im dekomprimierten Superblock-Body. Die libnsfdb-Doku beschreibt
nur eine Seite; die hier verwendeten Konstanten für Mehrseiten-Layouts sind
empirisch (aus der Sherlock-Baseline übernommen):

- Deskriptor: 14 Byte, erste 4 Byte = Seitennummer des Summary-Buckets.
- Residenter Anfang: 224 Byte + `(pages-1) × 14`.
- Jede out-of-body-Seite: 250-Byte-Header, 567 Deskriptoren à 14 Byte.
- Slot-Tabelle eines Buckets: 66-Byte-Header (`02`), `slot_count` +44,
  `footer_size` +50, `size` +6. Einträge stehen rückwärts vor dem Footer:
  `(offset: u16, size: u16)` relativ zum Bucket; RRV-Slots sind 1-basiert.
- Die Auflösung probiert bei Gruppenmarkern zusätzlich die low nibble bzw.
  Bits 16–19 aus Nachbar-Dekriptoren. Akzeptiert wird nur eine Note, deren
  RRV-Kennung exakt der erwarteten entspricht.

## Note-Header und Items

- Note-Signatur `04 00`. `size` +2, `rrv_identifier` +6, `note_class` +40,
  `number_of_note_items` +50, `non_summary_data_identifier` +56,
  `non_summary_data_size` +60. Moderne Notes können einen 64-Byte-Compact-Header
  (nur bis +64) oder den vollen 100-Byte-Header haben; ODS 20 nutzt 84 Byte.
  Für die Wahl des Headers zählt die deklarierte `size`, nicht die Slot-Länge
  (Slots können Padding enthalten).
- Ein Deskriptor (8 Byte): `name_id: u16`, `type_flags: u16`, `value_size: u16`,
  reserviert `u16`. Die Flag-Bits: `ITEM_SEAL=0x0002`, `ITEM_SUMMARY=0x0004`,
  `ITEM_NO_TYPE_WORD=0x0008`, `ITEM_PLACEHOLDER=0x0100`.
- **Wichtig:** `ITEM_SUMMARY` ist eine Heuristik, keine Garantie. Der tatsächliche
  Inline-Bereich endet bei `non_summary_data_identifier`, wenn dieser eine
  **relative Position innerhalb des Records** ist. Dann folgen dort die
  Non-Summary-Bytes. Ist der Identifier dagegen eine **Seitenzahl** und zeigt auf
  ein Objekt (`10 00`, Größe, passende RRV-ID, 68-Byte-Header), kommen die Bytes
  aus dessen Payload ab +68. Der Parser leitet die Inline-Summe aus dem Record bzw.
  der Objektgröße ab und löst eine minimale Flag-Abweichung per Subset-Sum.
- Beobachtete Abweichungen: unflag-bare Inline-Werte (`Form` mit Flags 0,
  `$UpdatedBy` mit 0x40), ein geflaggtes versiegeltes `Body`-Item im Non-Summary-
  Objekt, sowie eine veraltete Item-Anzahl im Header (26 statt 21 Deskriptoren).
  Die nutzbare Deskriptorzahl wird deshalb über Layoutpassung und Typplausibilität
  bestimmt; nach einer veralteten Anzahl können direkt Wertbytes folgen.
- Das Recordfenster ist `max(deklarierte Notengröße, Slot-Länge)`, begrenzt durch
  die Dateigröße. Ein Slot kann kleiner als die deklarierte Note sein, während
  die letzten Wertbytes im Bucket-Padding liegen.
- **Nibble-Schicht der Buckets:** In jedem 512-Byte-Block eines Summary-Buckets
  (außer dem Headerblock) ist das Byte bei Offset `0x42` verändert: Die unteren
  vier Bits sind die bucketweite Schlüsselnibble, die oberen vier Bits bleiben
  der Originalwert. Die originalen unteren Nibbles stehen zwei pro Byte gepackt,
  in umgekehrter Blockreihenfolge am Bucket-Ende (letzte `ceil(blocks/2)` Bytes,
  gedeckt durch `footer_size`). `descramble_bucket_nibbles` stellt sie in der
  privaten `Vec<u8>`-Kopie von `Database` wieder her. Ohne Decoding liest man
  z. B. `TERM?1` statt `TERM01` oder `Beispieltexb` statt `Beispieltext`;
  eine verfälschte Schlüsselnibble quittiert Notes mit „Bucket is corrupt“.
  Siehe `docs/validation.md` Abschnitt 10.
- Textlisten: `u16 count`, `count × u16 Länge`, dann die Einträge ohne Trenner.
  Nur wenn die Längen die Wertlänge exakt ausfüllen, wird der Wert als Liste
  akzeptiert. Numerische Werte sind little-endian IEEE-754 `f64`; TIMEDATE ist
  zwei `u32` (Centisekunden seit Mitternacht UTC; untere 24 Bit JDN + TZ/DST-Bits).

## Rich-Text / CD-Stream

- Der Non-Summary-Objekt-Payload beginnt typischerweise mit CD-Records ab
  Objekt-Offset `0x44` (68 Byte).
- Record-Rahmung: `[sig:u8][0xFF][u16 len]` (4 Byte), `[sig:u8][0x00][u32 len]`
  (6 Byte) oder `[sig:u8][len:u8]` (2 Byte). `len` schließt den Header ein;
  Records sind auf gerade Grenzen ausgerichtet.
- `CDTEXT` (Sig `0x85`): erste 4 Byte FONTID, danach Text (hier ASCII-basiert).
  `CDPARAGRAPH` (`0x6D`) erzeugt einen Absatzumbruch. Images: Header `0x7D`,
  Segmente `0x7C` (Größe `u16` bei +0, Daten ab +4). Datei-Hotspots `0xA9` mit
  Typ 4 liefern einen Namen; die zugehörigen `$FILE`-Bytes werden noch nicht
  aufgelöst.

## Verschlüsselung / Opaque-Container

Die klare Unterscheidung zwischen „verschlüsselt“ und „leer“ ist ohne Schlüssel
nicht immer beweisbar. Beobachtet:

- Originalzustand: Info2-Trailer `0x81010000`, RRV-Header nicht `06 20` und
  hoch-entropische Bucket-Inhalte. Nach dem Umschulden erschien bei App-B
  zunächst `0x81030000` und `database_flags=0xC240`.
- Ein deaktivierter Zustand kann auf Platte einen gültigen Header mit leerem
  Daten-RRV-Bucket zeigen, während Notes im Speicher bereits Dokumente auflistet.
  Erst `db.Compact()` über COM füllte die RRV.

Der Reader klassifiziert nur anhand der Struktur (`OpaqueOrEncrypted` wenn
Trailer ≠ 0 und/oder keine gültigen RRV-Header) und behauptet keine
Entschlüsselungsmöglichkeit.
