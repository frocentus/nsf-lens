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
  (Julian Day, Centiseconds) des TIMEDATE gewählt. Notes schreibt beide Kopien oft
  mit derselben Zeit; dann gilt die mit dem höheren `write_count`.
- CX ist ein bitorientierter LZ77-Variant (LSB-first, 3-Bit-Modus, Literal- und
  Backreference-Tokens, `run`-kodierte Längen/Offsets, Endemarke Länge ≥ `0x102`).
  Der Superblock-Body kann aus mehreren CX-Segmenten bestehen; im Body folgt
  jedem Segment `u32` Länge voraus.
- Notes liest beim Superblock nur Ströme, die drei Regeln einhalten: Rückverweise
  sind höchstens 256 Byte lang, sie überlappen sich nicht mit ihrem Ziel (Abstand ≥
  Länge), und vor der Endemarke steht ein Literal.
- Superblock-Block: Header 100 Byte, `u32` Stromlänge, Strom, Footer 12 Byte, ohne
  Endmarke und Auffüllung. Prüfsumme: XOR über alle `u32` von Länge und Strom, das
  letzte Wort mit Nullen ergänzt.
- Aufbau des Superblock-Bodys: Summary-Karte (14 Byte je Kartenseite, dann 8192 Byte
  für die letzte Seite), Non-Summary-Karte (8198,
  falls vorhanden), je Bitmap ein Deskriptor (20), aktuelle Kopie des Daten-RRV-
  Buckets, letzte Bitmap, `data_note_identifier_table`, Log geänderter Notes,
  Ordnerverzeichnis. Die Größen stehen im Superblock-Header.
- Daten-RRV-Bucket: Maßgeblich ist die Kopie im Body. Der Bucket in der Datei an
  `data_rrv_position` kann veraltet sein und dann nur `FFFFFFFF` enthalten. Die
  Prüfsumme (+18, XOR der Einträge) gilt nur in der Datei; im Body ist sie 0.
- Allocation-Bitmap: ein Bit je 256-Byte-Seite, 0 = belegt, 1 = frei. Eine Bitmap
  (4096 Byte) gilt für 8 MB. Deskriptor (20 Byte): Seite der Bitmap in der Datei,
  bei +6 längster freier Lauf, +8 freier Lauf am Anfang, +10 am Ende (je `u16`), +12
  XOR-32 der Bitmap. Nur die letzte Bitmap steht im Body, frühere in der Datei.
- Beim Überschreiten einer 8-MB-Grenze belegt Notes 16 Seiten für die nächste Bitmap,
  noch im alten Bereich, falls dort Platz ist, sonst am Anfang des neuen.
- Neuer Daten-RRV-Bucket: entsteht erst, wenn das nächste Dokument eine ID braucht und
  keine frei ist. Er beginnt mit der ersten ID, die über allen RRV-Buckets liegt
  (Dokumente und Design-Notes teilen sich den Bereich), nennt bei +2 seinen Vorgänger
  und steht im Body. Der alte wandert mit Prüfsumme in die Datei; die BDB erhält einen
  weiteren RRV-Deskriptor.
- Log geänderter Notes: `u32` Kapazität, `u32` nächster Eintrag, `u32` höchster
  benutzter Eintrag; danach ein Ringpuffer. Eintrag: TIMEDATE, Note-ID, `u16` Art
  (`02` vorhandenes Dokument, `12` vorhandene Design-Note, ohne Bit `02` neu, `01`
  gelöscht, `09` gelöscht mit verbliebenen Antworten). In
  ODS 55 ist er 94 Byte lang, mit `FFFF` bei +62 und der Originator-ID bei +66, in
  ODS 43 nur 14 Byte. Bei Antworten, auch bei späteren Änderungen, steht bei +46 die
  Universal-ID des Elterndokuments, beim Löschen nicht.
- Zeiten im Dateikopf: Datei-Offset 34 ist die neueste Änderungszeit aller Buckets,
  Offset `0x88` die des neuesten Dokuments. Ansichten aktualisieren sich nur, wenn
  beide mitgeführt werden.
- Zähler im Dateikopf (Datei-Offsets): `0x46` nächste Note-ID für Dokumente, `0x4A`
  (`u16`) freie IDs von dort bis zum Ende ihres RRV-Buckets, `0x68` benutzte RRV-
  Einträge, `0x3E` Seite des aktuellen Daten-RRV-Buckets, `0x3C` (`u16`) Anzahl der
  Bitmaps, `0x58` Dateilänge in Seiten, `0x3B6` Summary-Buckets, die je eine Note
  enthielten. `0x70` steigt beim Belegen von Platz, `0x6C` beim Freigeben. `0x336` zählt
  Seiten mit Daten: Summary-Buckets, Objekte und zusätzlich die Note-Records. Bei jeder
  Änderung eines Records kommt die Differenz der Größen dazu, geteilt durch 256 und
  gerundet. Steht dort 0, zählt Notes nicht mit.
- Datenbank ohne Dokument: `0x3E`, `0x42`, `0x46`, `0x4A` sind 0, im Superblock fehlen der
  Daten-RRV-Bucket und die Position dazu. Beim ersten Dokument entsteht der Bucket wie
  oben, mit Vorgänger 0; `0x42` nennt seitdem die erste Note-ID. Ohne jede Gestaltung
  fehlen auch die Summary-Karte und alle Namen in der BDB, samt der Länge vor dem UNK-Text.
- `data_note_identifier_table`: Liste der nicht gelöschten Dokumente. 18 Byte Kopf mit
  `u16` Anzahl (+4), `u16` Zahl der Läufe (+6) und `41` bei +8. Danach je Lauf 5 Byte:
  Länge − 1 (höchstens `FE`) und erste Note-ID; die IDs eines Laufs steigen um 4.
  Gelöschte Dokumente fehlen, ein Lauf wird dafür geteilt. Profildokumente stehen nie darin.
- BDB (modern): Header 66 Byte, Signatur `01 00`, Version 2, Compression 1 (CX),
  `uncompressed_size` +6, `write_count` +10, `stored_size` +14, UNK-Anzahl +26,
  UNK-Textgröße +34, RRV-Deskriptor-Anzahl +38; Footer 12 Byte. Der dekomprimierte
  Body beginnt mit den RRV-Deskriptoren (`u32 file_position | type_flag`,
  `u32 initial_rrv_identifier`), danach UNK-Tabelle und -Text.
- Von der BDB gibt es zwei Kopien; eine neue Fassung ersetzt die ältere. Bei +18 steht
  die Zeit, bei +54 das XOR aller `u32` des Headers (Feld selbst null). Der Footer
  enthält Zeit und XOR des gespeicherten Bodys. Passt die Prüfsumme des Headers nicht,
  ignoriert Notes die Kopie.
- UNK-Eintrag (modern): 10 Byte, Textoffset `u32`, Länge `u16`, Typ- und Klassenbyte
  bei +6/+7. Daraus werden Feldname und `FieldKind` abgeleitet.
- Neue Namen kommen ans Ende. Groß-/Kleinschreibung und ein anderer Werttyp ergeben
  keinen neuen Eintrag; Typ- und Klassenbyte sind das Typwort des ersten Werts.
- Hinter dem Text steht ab 21 Namen eine Hashtabelle, `u16` je Platz, Größe im Header bei
  +42: Nummer des Namens ab 1, 0 = frei. Hash: Name in Kleinbuchstaben, als LMBCS in
  `u32` zerlegt (mit Nullen ergänzt), XOR davon mal `0x9E3779B1`. Platz = Hash modulo
  Größe, bei Belegung der nächste. Ist mehr als die Hälfte belegt, wächst die Tabelle
  auf die nächste Primzahl ab 3 × Anzahl.
- Namen über etwa 64 KB: Der Text ist in Blöcke geteilt, Anzahl im Header bei +30. Ihre
  Längen stehen gemeinsam vor dem Text, die Textoffsets zählen über alle Blöcke.
- Ein CX-Segment enthält höchstens 64.918 Byte. Bei gesetztem Bit 31 der Länge folgen
  die Daten unkomprimiert.
- Größen und Positionen beider Kopien stehen im Dateikopf ab `0x270`. Reicht der Platz
  nicht, ziehen beide um; `0x64` zählt die Umzüge.
- Vor dem UNK-Text steht ein `u32` mit derselben Länge wie im Header (+34).
  Beide zählen **nur die Namensbytes**, nicht die vier Präfixbytes. Hinter dem
  Text folgt die Hashtabelle.
- Text ist LMBCS mit Optimierungsgruppe 1: Bytes ab `0x80` ohne Präfix sind
  CP850. Präfixe: `01` CP850-Zusatz, `02` Griechisch, `03` CP1255, `04` CP1256,
  `05` CP1251, `06` CP852, `08` CP1254, `0B` Thai, `0F` Steuerzeichen (+`0x20`),
  `10`/`11`/`12`/`13` CP932/949/950/936 (zwei Bytes; verdoppeltes Präfix = ein
  Byte), `14` UTF-16BE (`14 F6 hh` steht für Low-Byte null). `00` ist in
  Notes-Text ein Zeilenumbruch.
- Beim Schreiben wählt Notes die Gruppe eines Zeichens in dieser Reihenfolge:
  CP850-Byte ohne Präfix, dann `01` bis `06`, `08`, `0B`, `10` bis `13`, sonst
  `14`. Einige Symbole überspringen `02`, einige Zeichen stehen immer in `14`.
  Bei Griechisch, Hebräisch, Kyrillisch, CP852 und den Zwei-Byte-Gruppen kann
  außerdem die Gruppe des vorigen Zeichens weiter gelten. Die genauen Regeln
  stehen in `encode_lmbcs`.
- Moderner Note-Record: Header, Itemtabelle, Summary-Werte, 4 Byte je
  Antwortdokument, ggf. Non-Summary-Werte und höchstens 11 unbenutzte Byte. Stehen
  Non-Summary-Werte im Record, folgen 68 weitere Nullbytes, und
  `non_summary_data_identifier` ist ein Offset im Record.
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

Eine Kartenseite beschreibt 567 Buckets. Die letzte liegt im dekomprimierten
Superblock-Body, volle Seiten liegen in der Datei:

- Der Body beginnt mit 14 Byte je Kartenseite: Seitennummer (0 für die letzte),
  neueste Zeit, +12 größter freier Platz (248 bei der letzten).
- Inhalt einer Kartenseite: 21 Gruppen zu 10 Byte, dann 567 Einträge zu 14 Byte.
  `number_of_summary_buckets` zählt nur die Einträge der letzten Seite.
- Kartenseite in der Datei: 8192 Byte, Signatur `11 00`, Inhalt ab +40. Das jeweils
  erste Byte der 16 Sektoren (ab +40, alle 512 Byte) hat dasselbe untere Nibble, das
  sich bei jedem Schreiben ändert. Die ursprünglichen Nibbles stehen ab +0x16. Weicht
  eines ab, verwirft `nfixup` alle Notes der Seite.
- Slot-Tabelle eines Buckets: 66-Byte-Header (`02`), `slot_count` +44,
  `footer_size` +50, `size` +6. Einträge stehen rückwärts vor dem Footer:
  `(offset: u16, size: u16)` relativ zum Bucket; RRV-Slots sind 1-basiert.
- Weitere Header-Felder: Änderungszeit +10, Ende der Daten +40, freie Bytes +42.
  Die Daten beginnen bei 68, Records sind auf 4 Byte ausgerichtet, freie Slots sind
  `(0, 0)`. Frei = `size` − `footer_size` − 4 × Slots − 68 − Summe der Slotgrößen.
- Karteneintrag: Seite, TIMEDATE bei +4, Größenklasse +12, freie Bytes / 256 bei +13.
  Größenklassen: 3 = 8192 Byte (Footer 8), 4 = 16384 (16), 5 = 32768 (32),
  6 = 63488 (64).
- Je 27 Einträge bilden eine Gruppe: neueste Zeit, größter freier Platz (+8), +9 null,
  derselbe oder der zweitgrößte Wert. In der letzten Gruppe steht 248.
- Akzeptiert wird nur eine Note, deren RRV-Kennung exakt der erwarteten entspricht.

## Non-Summary-Buckets

ODS-43-Dateien legen Non-Summary-Objekte oft nicht auf eigenen Seiten ab, sondern
in gemeinsamen Buckets.

- Hat `non_summary_data_identifier` Bit 31 gesetzt, ist es eine Slot-Adresse:
  Bits 0–23 Bucketnummer ab 1, Bits 24–30 Slotnummer ab 1.
- Die Karte steht im Superblock-Body bei 8206, nach der Seite der Summary-Karte:
  70 Byte Vorspann, dann je Bucket 6 Byte (`u32` Seitennummer, zwei Bytes
  Freiplatz). Anzahl und Seitenzahl nennt der Superblock-Header (+18, +74).
- Aufbau, Slot-Tabelle und Nibble-Schicht sind wie bei Summary-Buckets; beobachtet
  wurden nur Buckets mit 32 KB.
- Der Slot enthält dasselbe Objekt wie sonst eine eigene Seite (`10 00`, Größe,
  RRV-ID, 68-Byte-Header) und ist auf vier Byte aufgefüllt.
- Karten mit mehreren Seiten sind unbestätigt und werden nicht gelesen.

## Verzeichnis der Universal-IDs

Erweiterbares Hashing in Seiten zu 4096 Byte. Aufbau und Hashfunktion sind aus
Dateien abgeleitet; alle 9.010 geprüften Einträge passen.

- Seitenkopf: `u32` Seitennummer mit `FF` im obersten Byte, `u32` 4096. In den
  Sektoren 1 bis 7 (je 512 Byte) ersetzt ein Schreibzähler das untere Nibble des
  ersten Bytes. Zähler und Originalnibble stehen ab +0x18, oberes Nibble zuerst.
- Der Inhalt beginnt bei +0x20, alle Offsets darin sind relativ dazu. Seite 2 ist das
  Verzeichnis (`u32` Blattnummern), Seite 3 der Kopf (`03 EE`, Tiefe +2, Kettenzahl 31
  bei +3, Einträge je Blatt +8, Verzeichnisgröße +0x24). Seiten 0 bis 3 liegen
  hintereinander, weitere Blätter anderswo.
- Blatt: `AF 1E`, Tiefe +2, Anzahl +4, ab +8 je Kette Anfang und Ende (`u16`; Kette 0
  ist unbenutzt), ab +0x88 Einträge zu 38 Byte: nächster, voriger, null (je `u16`),
  Originator-ID (28 Byte), Note-ID. Bei gelöschten Notes ist Bit 31 der ID gesetzt.
- Hash aus den vier `u32` a, b, c, d der Universal-ID (Reihenfolge wie im Note-Header):
  `a^b^c ^ a<<20 ^ c<<8 ^ c<<16 ^ c<<24 ^ d<<12 ^ d<<20`. Die unteren Bits wählen den
  Verzeichniseintrag. Kette = 1 + (Hash ohne die unteren *Tiefe* Bits) mod 31.
- Neue Einträge kommen an den Anfang ihrer Kette. Notes schreibt Folgenummer und
  -zeit auch beim Ändern einer Note fort.
- Eine volle Blattseite wird nach dem nächsten Hash-Bit geteilt. Ist ihre Tiefe schon
  die des Kopfs, verdoppelt sich vorher das Verzeichnis.
- Wo die Seiten liegen, steht in einer Tabelle (RRV-ID `0x106` in allen Testdateien):
  `1B 00`, Größe +2, Anzahl +0x10B, Kapazität +0x10F, ab +0x113 je Seite 12 Byte. Wird
  sie zu klein, zieht sie um.
- Datenbanken mit Anhängen haben ein weiteres Verzeichnis dieser Bauart mit Schlüsseln
  zu 4 statt 16 Byte (Kopf +4).
- Profildokumente stehen nicht im Verzeichnis.
- Ein zweites, ähnliches Verzeichnis (`AF 2F`, Kopf `04 EE`) ist nicht untersucht.

## Note-Header und Items

- Letztes Byte eines Item-Deskriptors: Folgenummer der Note, als das Item zuletzt
  geändert wurde. Das Byte davor nummeriert Items mit gleichem Namen.
- Summary-Items mit dem Typ aus der Namenstabelle haben kein Typwort (Flag `0008`);
  bei einem anderen Typ steht es am Anfang des Werts.
- Besteht ein Text oder Listeneintrag nur aus einem Zeilenumbruch, speichert Notes `0A`.
  Ein einzelnes `00` liest es dort als leer.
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
  aus dessen Payload ab +68. Eine kleine Seitenzahl kann in einer langen Note wie
  eine Position aussehen; das Objekt mit passender RRV-ID entscheidet. Die Payload
  kann länger sein als die Werte (68 ungenutzte Bytes nach dem Verschlüsseln
  kleiner Notes); dann gelten die Flags, wenn sie den Record aufklären. Der Parser leitet die Inline-Summe aus dem Record bzw.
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
- Datumswerte (`0x0400`): Nur Datum hat `FFFFFFFF` als erstes Wort, das oberste Byte ist
  0. Nur Uhrzeit hat `FFFFFFFF` als zweites Wort und zählt ohne Zeitzone. Leer sind acht
  Byte `FF`. In Gestaltungselementen kommen auch acht Nullbytes vor.
- Zeitzone im obersten Byte: Bit 0–3 Stunden, 4–5 Viertelstunden, 6 östlich, 7 Zone mit
  Sommerzeit. Bit 7 steht auch im Winter, die Stunden nennen immer die Normalzeit. Es
  ändert den Zeitpunkt nicht.
- Vor dem 14.09.1752 zählt Notes im julianischen Kalender.
- Datumslisten und Zeiträume (`0x0401`): `u16` Einzelwerte, `u16` Zeiträume, dann alle
  Einzelwerte zu 8 Byte, dahinter die Zeiträume zu 16 Byte.
- **Kurze Non-Summary-Werte** stehen im Record, hinter den Antwort-IDs. In kleinen Records
  geschah das bis 408 Byte und ab 448 nicht mehr, in Records um 20 KB bis 2.940 Byte. `non_summary_data_identifier` ist dann ihre Position, die Größe
  zählt nur die Werte, und das Flag `0x2000` bei +38 ist gesetzt. Ohne dieses Flag gilt die
  Note als beschädigt.
- **Non-Summary-Objekt** mit eigenen Seiten: beginnt auf einer beliebigen Seite. Header 68
  Byte: `10 00`, Größe `u32` (+2, noch einmal +46), RRV-ID (+6), Originator-ID der Note
  (+10, 28 Byte), Änderungszeit (+38), Prüfsumme (+58), Kopie der zwei Byte bei +84 im
  Note-Header (+62, meist 2). Danach alle Non-Summary-Werte in der Reihenfolge der
  Deskriptoren, ohne Lücken.
- Prüfsumme des Objekts: XOR aller `u32` der Werte. Jeder Wert beginnt mit einem neuen
  Wort und wird mit Nullen ergänzt.
- Ändern sich nur Summary-Werte, bleibt das Objekt stehen; Folgenummer und Zeiten in seinem
  Header werden angepasst. Sonst legt Notes ein neues an und gibt das alte frei.
- Lange HTML-Werte (`0x0015`) stehen in mehreren gleichnamigen Items; das erste
  beginnt mit 76 Nullbytes, das letzte endet mit einem.

### Antwortdokumente

- Die Antwort hat das Item `$REF` (Typ `0x0004`, Summary): `u16` Anzahl 1 und die 16 Byte der
  Universal-ID des Elterndokuments. Dessen Note-ID steht im Header der Antwort bei +80.
- Das Elterndokument zählt seine Antworten bei +54. Ihre Note-IDs (`u32`) stehen hinter den
  Summary-Werten, die neueste zuletzt. Dafür nutzt Notes die unbenutzten Bytes am Ende;
  reichen sie nicht, wächst der Record um 12 Byte.
- Eine neue Antwort gilt nicht als Änderung des Elterndokuments. Version, Zeiten und
  Sequenznummer bleiben, und es bekommt keinen Eintrag im Log.
- Passt der Record in keinen Bucket mehr, zieht die Liste in ein eigenes Objekt um: Flag
  `0x0080` bei +38, und statt der IDs steht die Seite des Objekts im Record. Bei einem kleinen
  Dokument geschah das mit der 15.794. Antwort. Der Aufbau des Objekts ist nicht untersucht.
- Die Datenbankoption „Don't support specialized response hierarchy“ (38,
  `LARGE_UNKTABLE` in der Meldung von Notes) setzt im Dateikopf bei `0x2C8` das Bit `0x80`
  und beim nächsten Kompaktieren das Bit `0x40`. Erst dann führt Notes keine Listen mehr:
  +54 und +80 bleiben 0, und nur `$REF` verbindet die Dokumente.
- Beim Kompaktieren entfernt Notes gelöschte Antworten aus den Listen.

### Löschvermerke

Von einem gelöschten Dokument bleibt ein Record an seinem Platz, mit derselben Note-ID und
Universal-ID. Die Sequenznummer steigt um 1, Sequenz- und Änderungszeit sind die der
Löschung. Items, Werte, Objekt und Anhänge entfallen.

- **Ohne Antworten:** 64 Byte, Flags (+38) `0x0003`, Klasse 1, ab +50 nur Nullen. In älteren
  Dateien kommen die Flags `0x0001` vor.
- **Mit Antworten:** voller Header von 100 Byte und dahinter die Antwort-IDs, Flags `0x0043`.
  Zugriffszeit (+64) ist die Löschzeit, die Anlagezeit (+72), die ID des Elterndokuments
  (+80) und die Anzahl der Antworten (+54) bleiben.
- Ein gelöschtes Dokument ohne Antworten verschwindet aus der Antwortliste seines
  Elterndokuments. Ist auch dieses gelöscht und war es die letzte Antwort, schrumpft es auf
  64 Byte und verschwindet seinerseits aus der Liste darüber.
- Der Wert bei +84 im vollen Header steigt mit jedem Speichern und beim Löschen um 1.
- Der RRV-Eintrag der Note bleibt. Im Verzeichnis der Universal-IDs bekommt ihre Note-ID das
  Bit `0x80000000`.
- Der RRV-Eintrag eines Anhangs wird `7FFFFFFF 00000000`, seine Seiten sind wieder frei.
  Jedes Dokument hat ein eigenes Objekt, auch bei gleichem Inhalt.

## Komprimierte Werte

Mit Design- oder Dokumentkomprimierung tragen Items das Flag `0x8000`. Der
gespeicherte Wert besteht dann aus

- dem Typwort (`u16`), sofern Flag `0x0008` es nicht ausschließt,
- `u32` Originalgröße, einschließlich des Typworts, falls vorhanden,
- einem CX-Strom, wie ihn auch Superblock und BDB verwenden.

Passt die Größe nach dem Entpacken nicht, gilt der Wert als beschädigt.

## Rich-Text / CD-Stream

- Jedes Item vom Typ `0x0001` enthält eine eigene Folge vollständiger CD-Records.
  Lange Felder verteilen sich auf mehrere gleichnamige Items; ihre Records werden
  aneinandergehängt. Auch Tabellen können über Itemgrenzen reichen.
- Record-Rahmung: `[sig:u8][0xFF][u16 len]` (4 Byte), `[sig:u8][0x00][u32 len]`
  (6 Byte) oder `[sig:u8][len:u8]` (2 Byte). `len` schließt den Header ein;
  Records sind auf gerade Grenzen ausgerichtet.
- `CDTEXT` (`0x85`): 4 Byte FONTID, danach LMBCS. NUL steht für einen
  Zeilenumbruch. Ein Record ist ein Textlauf mit einheitlichem Stil, kein Absatz.
- FONTID: Schriftart, Attribute (1 fett, 2 kursiv, 4 unterstrichen, 8 durchgestrichen),
  Farbe, Größe in Punkt. Vorgabe von Notes: `01 00 00 0A`.
- Notes schreibt Records mit höchstens 16.128 Byte und Items bis etwa 30.300 Byte. Die
  Items tragen die Flags `000B` und sind im vorletzten Byte des Deskriptors nummeriert.
- `CDPARAGRAPH` (`0x81`) beginnt einen Absatz. `0x6D` ist entgegen früherer
  Annahme kein Absatz, sondern `CDDECSFIELD`.
- Tabellen: `0xA3` Beginn, `0xA4` Zelle (`u8` Zeile, `u8` Spalte), `0xA5` Ende.
- Bilder: Header `0x7D` (`u16` Typ, Breite, Höhe; `u32` Größe, Segmentzahl),
  Segmente `0x7C` (`u16` Datengröße, `u16` Segmentgröße, Daten). Größe und
  Segmentzahl können beide null sein, obwohl Segmente folgen. Header mit Größe
  null und ohne Segmente sind häufig (1.199 im Korpus) und enthalten kein Bild.
- Datei-Hotspots `0xA9` mit Typ 4 liefern nur einen Namen; die Bytes stehen im
  `$FILE`-Objekt.
- Leere Platzhalter-Items (Flag `0x0100`) führt Notes nicht als Rich-Text auf.

## Dateianhänge

Ein `$FILE`-Item beschreibt die Datei, ihre Bytes stehen in einem eigenen Objekt.
Alle Werte little-endian.

`$FILE`-Wert: Typwort 3 @0, Objekttyp @2 (0 = Datei; Bits `0xE000` sind Flags),
RRV-ID des Objekts `u32` @4, Namenslänge @8, Hosttyp @10 (Maske `0x0F00`),
Kompression @12 (Maske `0x000F`: 0 keine, 1 Huffman, 2 LZ1), Dateiattribute @14,
Flags @16, Originalgröße `u32` @18, angelegt und geändert (TIMEDATE) @22 und @30,
Name (LMBCS) @38. Ein `$FILE`-Item mit anderem Typwort beschreibt keine Datei.

**Verschlüsselung:** Item-Flag `0x0010` heißt „verschlüsselt“. Es steht nicht im
SDK; belegt ist es durch dieselben Dokumente vor und nach `Encrypt()`. Das
bekannte `ITEM_SEAL` (`0x0002`) heißt nur „beim Verschlüsseln mit versiegeln“ und
ist auch bei jedem unverschlüsselten Anhang gesetzt.

**Objektrecord** (über den RRV-Eintrag als Dateiposition erreichbar): Signatur
`0x001B` @0, Gesamtgröße `u32` @2, SHA-1 als 40 Hexziffern @24, Länge als 8
Hexziffern @64, Daten ab @115. SHA-1 und Länge gelten für die **gespeicherten**,
also gegebenenfalls komprimierten Daten. Bei leeren Dateien ist das Feld null. Die
übrigen Kopffelder sind nicht gedeutet, für unkomprimierte Dateien aber fest: 1 @6;
@10 `0x80`, mit Daten `0x81`; 1 @22, wenn der Record länger als eine Seite ist; 8 @97,
wenn Daten da sind; `FF FF` @99; sonst null. Anders als Summary-Buckets haben diese
Records keine Nibble-Schicht.

Der Record belegt ganze Seiten an einem Stück, ohne Ausrichtung und auch über 8-MB-Grenzen
hinweg (beobachtet bis 20 MB). Seine ID kommt aus einem eigenen RRV-Bucket: Datei-Offset
`0x14` ist dessen Seite, `0x18` die nächste ID, `0x1C` (`u16`) die Zahl der freien. Ist er
voll, folgt ein neuer mit dem nächsten Bereich hinter allen vorhandenen, wie bei Dokumenten.
Jede Datei hat ein eigenes Objekt, auch bei gleichem Inhalt. Das `$FILE`-Item trägt die
Flags `0x0007`, hinter dem Namen steht ein Füllbyte, und die Note das Flag `0x0004`.

**Verweis im Rich-Text:** Hotspot-Record `A9 FF`, `u16` Länge, `u16` Typ 4 (Datei), `u32`
Flags (`9`), `u16` Länge der Namen, dann der Name im Item und der angezeigte, beide mit
Nullbyte. Es folgt, was zu sehen ist (bei Notes Symbol und Name), und `AA 02` als Ende.
Ohne Verweis zeigt Notes die Datei unter dem Dokument.

**Huffman:** `u32` Summe aller Originalbytes, dann Blöcke aus `u16` Tabellengröße,
Baum (`i16`-Paare) und Codebits, höchstwertiges Bit zuerst. Knoten `n` hat die
Einträge `2n` (Bit 1) und `2n+1` (Bit 0); `-m` führt zu Knoten `m`, 0–255 ist ein
Byte, 256 beendet den Block. Der nächste Block beginnt an der Bytegrenze.

**LZ1** (nirgends dokumentiert, aus Paaren bekannter Dateien und der von Notes
geschriebenen Objekte abgeleitet): Folge von Chunks aus `u32` gespeicherter Größe,
`u32` Originalgröße, `u16` Flags (1 komprimiert, 2 unverändert, 4 letzter Chunk)
und Daten. Chunks sind unabhängig, beobachtet bis 16.385 Originalbytes. Codes,
höchstwertiges Bit zuerst:

| Bits | Bedeutung |
|---|---|
| `0` + 8 | Byte |
| `10` + 7 | Distanz 1–128 |
| `11` + 11, erste drei Bits nicht `111` | Distanz 129–1920 |
| `11111` + 12 | Distanz ab 1921; zwölf Einsen beenden den Chunk |

Nach jeder Distanz folgt die Länge: 4 Bits `k`. 0–7 bedeutet `k + 2`; bei 8–11
folgen 4 Bits zu `10 + 16·(k−8)`, bei 12–15 folgen 8 Bits zu `74 + 256·(k−12)`.

## MIME und Mail-Kopffelder

- `TYPE_MIME_PART` ist `0x0019`; `0x0018` ist `TYPE_CALENDAR_FORMAT` (Sherlock und
  libnsfdb geben `0x0018` an).
- `MIME_PART` (20 Byte): `u16 version=2`, `u32 flags` +2 (1 Boundary, 2 Header,
  4 Inhalt im Objekt, 8 gemeinsames Objekt), `u8 type` +6 (1 Prolog, 2 Body,
  3 Epilog, 4 Abrufinfo, 5 Nachricht), `u16` Datenlänge +8, Boundary-Länge +10,
  Headerlänge +12. Es folgen Boundary-Zeile, Header und Daten.
- Gleichnamige Items bilden die Nachricht in ihrer Reihenfolge: Prolog je
  Multipart, Body je Blatt, Epilog zum Schließen. Einer eingebetteten Nachricht
  (Typ 5) folgen ihre Teile ohne eigenes Ende.
- Mit Flag 4 bestehen die Daten nur aus einem Dateinamen; der Inhalt ist das
  `$FILE` dieses Namens (bei Dubletten z. B. `x.002.bin`) und bereits decodiert.
  Lange Texte legt Notes als `mime.txt`, `mime.htm` oder `mime.dat` ab.
- `TYPE_RFC822_TEXT` (`0x0502`), 14 Byte Kopf: `u16 14`, `u32 flags` (Maske 7:
  0 Adresse, 1 Datum, 2 Text; 0x10 Liste), `u16` Länge des Notes-Werts +6, des
  Namens +8, des Trenners +10 und des Originaltexts +12. Es folgen Notes-Wert
  (LMBCS, TIMEDATE oder Textliste), Name, Trenner und Original.
- Beim Verschlüsseln ersetzt Notes jedes MIME-Item durch ein `$SealData`-Item; die
  Kopffelder bleiben lesbar.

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
