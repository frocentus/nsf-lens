# Messprotokoll und Annahmenprüfung

Stand: 2026-12-21. Alle Zahlen sind mit dem Build dieses Snapshots gemessen. Lokale
Inhalte (Feldwerte, Namen, Body-Texte) bleiben in `corpus/` und `out/` und sind nicht
Teil des Repositories. Dieses Dokument enthält nur Zähler, Strukturbefunde und
Beispiel-IDs.

## 1. Korpus

`scripts/inventory.ps1` inventarisierte 50 Dateien unter `%NOTES_DATA_DIR%`:

| Merkmal | Verteilung |
|---|---|
| Endung | 10 × `.nsf`, 40 × `.ntf` |
| ODS | 20: 5 Dateien, 43: 12, 52: 23, 55: 10 |
| Datei-Header-Größe | 768: 5, 1024: 35, 2048: 10 |
| LSIG | bei allen `1A 00` |

Die Datei-Header-Größe ist **nicht** die ODS-Version. Für die Tests wurden 18 Dateien
(183,5 MiB) nach `corpus/fixtures` kopiert: alle zehn `.nsf` aus dem Stammverzeichnis
sowie acht Templates, die alle vier ODS-Varianten abdecken. Ein SHA-256-Manifest liegt
lokal in `corpus/fixture-manifest.csv`. Die übrigen Dateien wurden nur inventarisiert,
nicht kopiert.

## 2. Referenz-Baseline (Sherlock NSF Parser 0.1.23)

Quelle: <https://github.com/Sherlock-Forensics/sherlock-nsf-parser>, Commit
`5e3ee051e072d11f73677f2a65f35ed759aca5c3`, Apache-2.0. Gebaut mit dem
GNU-Rust-Toolchain, da auf dem Rechner kein MSVC-Linker konfiguriert ist.

Ein erster Baseline-Lauf überschrieb Ausgaben wegen gleicher `BaseName` (z. B.
`log.nsf` und `log.ntf`). Die folgenden korrigierten Werte stammen aus einem Lauf mit
eindeutigen Dateinamen.

| Datei | ODS | RRV-Einträge | verifizierte Notes | Live-Dokumente |
|---|---:|---:|---:|---:|
| AgentRunner.nsf | 55 | 29 | 19 | 0 |
| alog4.ntf | 43 | 21 | 14 | 0 |
| bookmark.nsf | 55 | 859 | 702 | 0 |
| bookmark.ntf | 52 | 794 | 677 | 0 |
| dba4.ntf | 20 | 14 | 12 | 0 |
| defaultdesigns.ntf | 52 | 234 | 222 | 0 |
| App-A.nsf (Originalzustand, verschlüsselt) | 55 | 0 | 0 | 0 |
| headline.nsf | 55 | 132 | 123 | 0 |
| help145_admin.nsf | 55 | 2119 | 2072 | 2010 |
| help145_client.nsf | 55 | 616 | 579 | 507 |
| help145_designer.nsf | 55 | 99 | 72 | 0 |
| app-b.nsf (Originalzustand, verschlüsselt) | 55 | 0 | 0 | 0 |
| imapcl5.ntf | 20 | 44 | 39 | 1 |
| log.nsf | 55 | 366 | 357 | 0 |
| log.ntf | 52 | 368 | 357 | 0 |
| mail145.ntf | 52 | 1432 | 1276 | 0 |
| mailbox.ntf | 52 | 253 | 231 | 0 |
| names.nsf | 55 | 480 | 432 | 0 |

Summen: **7.860 RRV-Einträge**, **7.184 identitätsgeprüfte Notes**, **2.518
Dokumentklassen-Notes** (davon 2.517 in den beiden Hilfedatenbanken, eine in
`imapcl5.ntf`). Die 0 bei App-A/app-b sind kein Beweis für leere
Datenbanken; siehe Abschnitt 5.

Sherlock dokumentiert selbst, dass es Verschlüsselung nicht erkennt und keine Items
bzw. Bodies für die beiden Dateien liefert. Das war der wichtigste Ausgangsbefund:
Die beiden für die Praxis interessanten Anwendungsdatenbanken waren für die
Referenzimplementierung stumm.

## 3. Eigener Rust-Parser: Containerebene

Der Kern (`crates/nsf-core`) liest:

- LSIG/Datei-Header, DBINFO-Kernfelder, Information2 mit vier Superblock-Slots und
  zwei BDB-Slots;
- Superblock-Header/Footer, CX-Dekomprimierung (einzelne Ströme und length-prefixed
  Ketten);
- BDB (moderne komprimierte und pre-Notes-5-Variante), RRV-Bucket-Deskriptoren,
  UNK-Feldnamen und Feldtypen;
- globale Summary-Bucket-Deskriptor-Karte; RRV-Einträge; Bucket-Header und
  rückwärts gespeicherte Slot-Tabelle; Note-Header; Identitätsprüfung gegen die
  RRV-Kennung;
- Legacy-ODS-20-Kette über `previous_bucket_position` und direkte Dateioffsets.

Ergebnis auf den 18 Ausgangs-Fixtures: **alle Zählungen (RRV-Einträge, verifizierte
Notes, Live-Dokumente) stimmen für jede Datei mit der korrigierten
Sherlock-Baseline überein** – Summe 7.860 / 7.184 / 2.518. Das ist der
differentielle Nachweis für die Container- und Auflösungsschicht. Zusätzlich wurde
jede Datei über Notes-Header, Klassenhistogramm und Bucket-Header-Struktur geprüft;
bei den 17 lesbaren Dateien gibt es 7.184 verifizierte Records, die übrigen Einträge
sind erwartete Nicht-Notes-Objekte (überwiegend Signatur `0x001B`).

Die beiden Ausgangs-Fixtures von App-A und app-b werden als
`OPAQUE_OR_ENCRYPTED` klassifiziert statt als leere lesbare Datenbank:

- App-A: Info2-Trailer `0x81010000`, Daten-RRV bei Seite 1792 beginnt nicht
  mit `06 20`; BDB-/Bucket-Bereiche sind nicht als klare Strukturen lesbar.
- app-b: derselbe Trailer, Daten-RRV bei Seite 2560 beginnt mit `ED 60 ...`.
- Im gesamten 50-Dateien-Inventar kommt `0x81010000` nur bei diesen beiden Dateien
  vor; alle anderen haben dort `0`. Das ist ein starkes Korrelat, **kein**
  dokumentiertes Encryption-Flag. Der Code nennt das Feld deshalb neutral
  `trailer` und die Klassifikation `OpaqueOrEncrypted`.
- Die Prüfung ist strukturell: Ein Info2-Trailer ungleich null zusammen mit keinen
  gültigen RRV-Einträgen bzw. ungültigen RRV-Headern führt zu dieser Klasse.
  Ein verschlüsselter Container mit zufällig weiterhin gültig aussehender
  RRV-Struktur würde so nicht sicher erkannt; die Erkennung ist also ein
  nachweisbasierter Hinweis, keine Entschlüsselungsfunktion.

Ein Zwischenstand nach dem Deaktivieren der Verschlüsselung zeigte, dass auch ein
formal gültiger Container unvollständig sein kann: Bei App-A war der Trailer
bereits 0 und der RRV-Header gültig, der Daten-RRV-Bucket aber komplett mit `FF`
gefüllt. Der Parser sah dann 64 Design-Notes und 0 Dokumente, während Notes COM
bereits 41 Dokumente auflistete. Ohne Oracle ist dieser Zustand nicht von einer
absichtlich dokumentlosen Datenbank zu unterscheiden. Das unterstreicht: Für
kritische Extraktionen muss der Plattenstand gegen Notes geprüft werden.

## 4. Feld- und Inhaltsauszug

### 4.1 Warum die naive Item-Regel nicht reicht

Die Auswertung der 7.184 Notes ergab drei reale Layoutbesonderheiten:

1. **`ITEM_SUMMARY` ist nicht bei jeder Note eine verlässliche Speicherort-Angabe.**
   In App-B-Kontakten kann `Form` mit Flags `0x0000` oder `$UpdatedBy` mit
   `0x0040` trotzdem inline stehen; umgekehrt kann ein doppeltes versiegeltes
   `Body`-Item mit Summary-Bit im Non-Summary-Bereich liegen. Ein naiver
   Flag-Walk liefert dort verschobene, also falsche Felder.
2. **Non-Summary kann innerhalb des Note-Records liegen.** Der Non-Summary-Identifier
   ist nicht immer eine Seitenzahl (`identifier << 8` → Objekt mit 68-Byte-Header).
   Bei den Kontakten zeigt er auf einen **relativen Offset im Note-Record**; die Werte
   stehen hinter den Inline-Werten. `non_summary_size` ist dann die Länge genau dieses
   Bereichs. Beide Formen werden anhand der Grenzen und des verifizierten Headers
   unterschieden.
3. **Der Header kann eine zu große Item-Zahl tragen.** Bei App-A-Note `0x90E`
   standen im Header 26 Items, tatsächlich folgten aber nur 21 valide Deskriptoren;
   danach begannen direkt die Werte. Der Parser erkennt die längste Deskriptorfolge,
   deren Name-IDs alle in der UNK-Tabelle existieren (Rückfall auf die BDB-Namensliste)
   und markiert die Korrektur mit `header_count_adjusted`. Die 21 Felder stimmen
   danach mit Notes COM überein (u. a. `Form=FormExample`, `status=Abgelehnt`).

Der moderne Item-Walk (`walk_items_adaptive`) leitet deshalb aus dem Record und dem
verifizierten Non-Summary-Bereich die Anzahl der Inline-Bytes ab und löst per
Subset-Sum eine Zuordnung, die möglichst wenige Konflikte mit den
`ITEM_SUMMARY`-Flags hat. Größen und Header-/RRV-Identität müssen exakt passen;
sonst wird auf den flag-basierten Walk zurückgefallen und der Rest als Lücke
gemeldet. Die Tests in `crates/nsf-core/src/item.rs` decken die drei Fälle mit
synthetischen Records ab.

### 4.2 Abdeckung

Die folgenden Zahlen sind der Stand **vor** der in Abschnitt 10 beschriebenen
Nibble-Decodierung. Aktuell gelten 7.235/7.235 vollständige Item-Walks; die
weiteren aktualisierten Summen stehen in Abschnitt 10.3.

Aggregat über die 17 lesbaren Ausgangs-Fixtures (mit dem aktuellen Parser):

- **7.184 von 7.184 Notes (100 %)** haben einen vollständigen Item-Walk; es bleiben
  keine `ValueOverrunsRecord`/`Unexplained`-Fälle im Ausgangskorpus.
- **2.555 Notes** mit nichtleerem CD-Stream, **273.912 CD-Records**,
  **2.406 eingebettete Bilder** mit zusammen ca. **12,48 MB** extrahierten Bytes.
- **0 `$FILE`-Dateianhänge** wurden extrahiert; diese Auswertung war damals noch
  nicht implementiert (jetzt Abschnitt 17).
- Die Non-Summary-Payload-Abrechnung (`external_bytes_used == available`) stimmt
  bei allen Notes mit Non-Summary-Daten überein.

Nach dem Entschlüsseln und Kompaktieren (Abschnitt 5):

| | App-A | App-B |
|---|---:|---:|
| Dateigröße | 2.101.248 | 1.290.240 |
| RRV-Einträge | 153 | 146 |
| verifizierte Notes | 105 | 133 |
| `DOCUMENT`-Klasse roh | 41 | 33 |
| davon wahrscheinliche Deletion-Stubs (64-Byte-Header, 0 Items) | 0 | 13 |
| Live-Dokumente | **41** | **20** |
| Design-Notes | 62 | 98 |
| Notes mit Non-Summary-Daten | 75 | 71 |
| HTML-Felder | 0 | 0 |
| Rich-Text-Felder | 131 | 100 |
| CD-Notes / CD-Records | 6 / 43 | 3 / 19 |
| Bild-Anhänge / Bytes | 5 / 3.314 | 2 / 1.305 |
| Item-Walk vollständig | 105/105 | 133/133 |

Die 13 App-B-„Dokumente“ mit 64-Byte-Header und 0 Items werden nicht als
Live-Dokumente gezählt; Notes COM `AllDocuments` liefert ebenfalls nur die 20
übrigen. Die Einordnung als Lösch-Stub ist eine Formheuristik, kein dokumentiertes
Flag.

### 4.3 Unabhängiges Notes-COM-Oracle

Die hier und im ersten Teil von Abschnitt 8.1 dokumentierten Roh-/API-
Abweichungen wurden durch die in Abschnitt 10 beschriebene Nibble-Decodierung
geklärt; die historischen Einzelbeispiele bleiben als Herleitung stehen.

Die installierte Version ist HCL Notes/Domino 14.5.100.26062. Der entscheidende
Aufruf in Windows PowerShell ist

```powershell
$session = New-Object -Com 'Lotus.NotesSession'
$session.Initialize()
$db = $session.GetDatabase('', 'C:\Pfad\zur\Kopie.nsf')
```

Die versuchte ProgID `Notes.NotesSession` lieferte in unserer Umgebung dagegen ein
`System.__ComObject` ohne nutzbare Notes-Member. Ein erster Versuch, Notes so zu
starten, hatte Lesezugriffe auf lokale Dateien ausgelöst (Notes schrieb
Startmetadaten). Die betroffenen Originale und die Fixture-Kopie wurden aus den
vorher hash-verifizierten Sicherungen wiederhergestellt; die Wiederherstellung wurde
gegen alle 50 Inventar-Hashes geprüft. Seitdem gilt: Notes nur auf separaten Kopien
öffnen, Originale nur nach ausdrücklicher Notwendigkeit und mit Vorher-/Nachher-Hash.

`scripts/notes-oracle.ps1` exportiert über `AllDocuments` NoteID, UNID,
Item-Anzahl, Deleted-Flag, ausgewählte Felder, Views und EntryCounts als Text oder
JSON. Für die beiden entschlüsselten Anwendungsdatenbanken (`corpus/final2`) ergab
der Vergleich:

| Prüfung | App-A | App-B |
|---|---:|---:|
| Notes `AllDocuments.Count` | 41 | 20 |
| Parser Live-Dokumente | 41 | 20 |
| NoteID-Menge vollständig im Parser | 41/41 | 20/20 |
| UniversalID exakt | 40/41 | 18/20 |
| `Form`-Feld exakt | 39/41 | 20/20 |
| von Notes `Items.Count` | 30/41 | 20/20 |

Die drei damals beobachteten UNID-Abweichungen betrafen einzelne niedrige Bits
(konkrete Dokument-IDs und UNID-Werte sind hier nicht aufgeführt). Die Bytes
wurden auf der Platte und über COM erneut geprüft. Die Abweichungen wurden
später durch die in Abschnitt 10 beschriebene Nibble-Decodierung vollständig
geklärt; die UNID-Ausgabe stimmt seither mit `NotesDocument.UniversalID` überein.

Auch die damals bei zwei App-A-Dokumenten beobachteten einzelnen Zeichen
abweichenden Textwerte (Parser-Plattenwert vs. Notes COM) waren Teil derselben
Nibble-Schicht und sind nach der Decodierung beseitigt. Die historischen
Beispielwerte werden hier aus Datenschutzgründen nicht wiedergegeben.

Die Item-Anzahl-Differenzen sind kein Beleg für fehlende Felder: Notes
`Items.Count` blendet einzelne interne/doppelte Items aus. Beispiel `0x8FE` hat
laut Parser 27 Deskriptorwerte (u. a. mehrfach `history`, `letters`, `$FILE`),
Notes `Items` listet 25 Namen und lässt zwei `letters`-Einträge weg. Die
Identitätsprüfung und der Größenabgleich arbeiten auf den Deskriptoren, nicht auf
dieser API-Sicht.

**Rich-Text-Gegenprobe:** Für `help145_client.nsf`, Note `0x8FA`, liefert Notes
`GetFirstItem("Body").Text` 1.093 Zeichen; der Parser liefert 1.233 Zeichen
(einschließlich der von uns eingefügten Zeilenumbrüche) aus 723 CD-Records.
Nach Entfernen aller Nicht-ASCII-Zeichen (Notes enthält zweimal `®`, U+00AE) und
aller Whitespaces sind beide Texte **exakt gleich (871 Zeichen)**. Damit ist die
CD-Text-Extraktion für dieses reale Dokument unabhängig vom Sherlock-Parser belegt.
Die Bild-Anhänge wurden noch nicht byteweise gegen Notes geprüft.

## 5. Verschlüsselung deaktivieren und compaktieren – was realmente passierte

Der Benutzer deaktivierte die Verschlüsselung von App-A und App-B in Notes.
Die Beobachtung in mehreren Snapshots:

1. Ausgangszustand: App-A (2,6 MB) und App-B (47,4 MB) sind mit
   `0x81010000` markiert; RRV-Daten unlesbar. Notes COM zeigte die Datenbanken
   bereits mit 41 bzw. 20 Dokumenten (nach Benutzer-Login).
2. Nach dem Umschalten erschien App-B zunächst weiter mit `0x81030000` und
   Flags `0xC240`; der Parser klassifizierte `OPAQUE_OR_ENCRYPTED`. Danach wurden
   beide Dateien deutlich kleiner (App-A 2.101.248 Byte, App-B 1.290.240
   Byte), der Info2-Trailer war 0, RRV-Header gültig – aber der Daten-RRV-Bucket
   war noch/allerdings mit `FF` gefüllt. Parser: 64 bzw. 98 Design-Notes, 0
   Dokumente; Notes COM: weiterhin 41 bzw. 20 Dokumente.
3. Aufruf von `db.Compact()` über Notes COM auf beiden Datenbanken (Rückgabe jeweils
   0) führte dazu, dass der Daten-RRV-Bucket danach die Dokumentverweise enthielt.
   Parser: App-A 105 verifizierte Notes / 41 Live-Dokumente; App-B 133 / 20
   Live-Dokumente (13 zusätzliche, wahrscheinliche Lösch-Stubs mit 64-Byte-Header).
   Die NoteID-Mengen stimmen mit Notes COM überein.
4. Der Benutzer beendete Notes vollständig; danach wurde `corpus/final2` als
   endgültiger Platten-Snapshot kopiert. Der App-A-Hash änderte sich beim
   Beenden nochmals ; App-B blieb gleich. Alle Berichte in
   Abschnitt 4.3 beziehen sich auf `corpus/final2`.

**Fazit:** In diesem Lauf war das Deaktivieren allein nicht ausreichend, damit ein
unabhängiger Leser die Dokumente auf der Platte sieht. Ein Notes-seitiges
`db.Compact()` (oder ein gleichwertiger vollständiger Neuschreibvorgang) war nötig,
um die Dokument-RRV persistent zu füllen. Die Dateigrößen allein oder ein gültiger
Header sind kein Nachweis für Vollständigkeit. Ein NSF-Schreiber müsste dieselbe
Konsistenz herstellen, nicht nur Bytes kopieren.

## 6. Annahmenstatus und bewusste Grenzen

- **Bestätigt:** Header-Layouts, Superblock/BDT-/Bucket-Auflösung, ODS-20-Sonderfall,
  Identitätsprüfung, Feldnamen aus UNK, typische Text-/Zahlen-/Datums-/Listenwerte,
  CD-Text für das geprüfte Dokument, COM-Oracle über `Lotus.NotesSession`.
- **Bestätigt nach Korrektur:** `ITEM_SUMMARY` ist eine starke, aber keine
  ausreichende Speicherort-Heuristik; Non-Summary-Identifier kann relativ im Record
  oder als Seitenoffset auf ein Objekt zeigen; Header-Itemanzahl kann veraltet sein.
- **Teilweise:** Eingebettete Bilder werden gesammelt und benannt, aber nicht gegen
  Notes byteweise geprüft. `$FILE`-Dateianhänge: siehe Abschnitt 17. Text ist
  ASCII-basiert; LMBCS-Sonderzeichen werden in `body_text` nicht dargestellt (in
  normalen Textfeldern werden nicht-ASCII-Bytes als `.` gezeigt).
- **Nicht gelöst:** decodieren verschlüsselter DBs (benötigt Notes-ID/Schlüssel);
  verborgene Felder/Semantik von Formularen und Ansichten; mehrere
  Non-Summary-Objekte pro Note; unbekannte
  UNID-/Form-Abweichungen; Writer.
- **Keine Panics als Ziel:** Alle Längen/Offsets werden geprüft. Der deterministische
  Smoke-Test `cargo run --release -p nsf-core --example robustness_smoke -- corpus/fixtures`
  prüfte 18 Dateien mit 684 abgeschnittenen oder an einzelnen Headerbytes
  mutierten Varianten durch `Database::open` + `inspect`: **0 Panics** (180
  abgeschnittene Varianten öffneten noch, der Rest wurde sauber abgelehnt). Ein
  coverage-guided Fuzz-Lauf über alle 50 Dateien mit zufälligen Mutationen und
  Zeitbudget steht noch aus.

## 7. Reproduktion

```powershell
cargo +stable-x86_64-pc-windows-gnu test
cargo +stable-x86_64-pc-windows-gnu build --release
.\target\release\nsf-lens.exe check (Get-ChildItem corpus\fixtures -File).FullName
.\target\release\nsf-lens.exe inspect corpus\final2\App-A.nsf
cargo +stable-x86_64-pc-windows-gnu run -q -p nsf-core --example corpus_probe -- corpus/final2

# Nur auf einer Kopie; Notes öffnet/schreibt Metadaten!
powershell -NoProfile -STA -File scripts\notes-oracle.ps1 `
  -DatabasePath (Resolve-Path 'corpus\oracle-input\App-A.nsf').Path `
  -Fields 'Form,Subject,firstName,lastName' -Json
```

`corpus/`, `out/` und `references/` sind in `.gitignore` und nicht Bestandteil der
Abgabe. Das lokale `corpus/final2` war der Plattenstand nach dem kontrollierten
Entschlüsseln/Kompaktieren und wurde später durch erneutes Öffnen mit Notes
verändert (siehe Abschnitt 8). Aktueller unveränderlicher Working-Snapshot ist
`corpus/v2/pristine`; `corpus/fixtures` enthält die unveränderten
Ausgangskopien (inklusive der beiden damals verschlüsselten Dateien).

## 8. Nachtrag: feldgenauer COM-Abgleich und Item-Lücken (Fortsetzung)

Für den zweiten Lauf wurden neue, getrennte Kopien angelegt:
`corpus/v2/pristine` ist der reine Parser-Snapshot (App-A SHA-256 `[lokaler Hash entfernt]`,
App-B `[lokaler Hash entfernt]`), `corpus/v2/oracle-start` die getrennte Oracle-Kopie.
`corpus/final2` wurde inzwischen durch einen späteren Notes-Oracle-Lauf verändert
und ist deshalb nicht mehr der unveränderliche Referenzsnapshot. Notes mutiert
Dateien beim Öffnen – auch wenn man nur liest.

### 8.1 Automatischer Feldvergleich

Neue Werkzeuge:

- `nsf-lens export <datei> --output <json>` exportiert versioniertes JSON
  (`nsf-lens-export/v1`): Dokumente, NoteID, UNID, Felder mit NameID, Flags,
  deklariertem/effektivem Kind und typisiertem Wert.
- `scripts/notes-oracle.ps1 -AllItems -Json` exportiert alle Notes-Items
  (Name, Typ, ValueLength, IsSummary, Text) über `Lotus.NotesSession`.
- `scripts/compare-oracle.ps1` vergleicht beides automatisch und schreibt einen
  JSON-Bericht (`out/oracle-diff-v2-*.json`).

Ergebnis auf `corpus/v2/pristine` gegen `corpus/v2/oracle-start`:

| Metrik | App-A | App-B |
|---|---:|---:|
| Dokumente Oracle / Export / fehlend | 41 / 41 / 0 | 20 / 20 / 0 |
| UNID exakt | 41/41 | 20/20 |
| vergleichbare Business-Werte übereinstimmend (inkl. ASCII-Faltung) | 512 | 300 |
| Business-Werte abweichend | 0 | 0 |
| Business-Werte mit fehlendem Feldnamen | 6 | 0 |
| zusätzliche Exportfelder, die Notes `Items` nicht listet | 9 | 6 |
| nicht wertvergleichbare Typen (Rich-Text, Time, `$FILE`, …) | 96 Felder | 40 Felder |

„Business“ heißt hier: Feldname beginnt nicht mit `$`. Texte werden CRLF/LF-
normalisiert; Nicht-ASCII-Zeichen werden auf der Oracle-Seite wie im Reader zu `.`
gefaltet. Von Notes nicht unterscheidbare doppelte Feldnamen (z. B. `history`)
werden nur einmal verglichen, weil `NotesDocument.Items` für alle Einträge eines
solchen Namens den ersten Text liefert. `$MIMETrack`, `$UpdatedBy`, `$FILE`,
`$NoteHasNativeMIME` usw. werden separat gezählt: Notes ändert diese Metadaten
beim Öffnen, und `$FILE` wird vom Reader nicht als Text-Item geliefert.

**Zwischenstand vor der Decodierung:** Ohne die in Abschnitt 10 beschriebene
Nibble-Rückgewinnung waren es 793 übereinstimmende von 818 Business-Werten,
19 Wertabweichungen und drei UNID-Abweichungen. Beispiele der damaligen
Rohwerte: `TERM?1` statt `TERM01`, `AuditExbmple` statt `AuditExample`,
`Beispieltexb` statt `Beispieltext`, `2026-11-13 02:46` statt `22:46`.
Die Unterschiede waren keine zufälligen Bitfehler, sondern die fehlende
Nibble-Schicht. Das Muster zeigte sich auch in einem frisch von Notes erzeugten
Ziel-NSF; das war der entscheidende Hinweis auf eine aktive Formatkodierung.

Sechs App-A-Felder (`deaktiviert`, NameID 107) bleiben als **Namenslücke**
bestehen: Der Wert wird gelesen, aber der UNK-Name ist in beiden BDB-Slots leer.

### 8.2 Die letzten sechs Item-Lücken sind geschlossen

Die 17 lesbaren Ausgangs-Fixtures hatten nach der Item-Recovery **7.184 von
7.184** Notes mit vollständigem Item-Walk; nach der Nibble-Decodierung sind es
**7.235 von 7.235**. Die Ursachen der letzten Item-Lücken:

- Bei `bookmark.nsf`/`bookmark.ntf`/`mail145.ntf`/`names.nsf` standen hinter
  einer veralteten, zu großen Itemanzahl Wertbytes, die wie weitere Deskriptoren
  aussahen. Die Itemanzahl wird jetzt nicht nur auf gültige NameIDs geprüft,
  sondern für jeden Kandidaten ein vollständiges Layout (Inline-/Non-Summary-
  Abgleich + Typplausibilität) versucht; der größte sauber passende Kandidat gewinnt.
- Bei `bookmark.ntf`, Note `0x12A6`, war der Bucket-Slot mit 322 Byte kleiner als
  die deklarierte Notengröße (332 Byte); die letzten zehn Wertbytes lagen noch
  innerhalb des Bucket-Paddings. Das Recordfenster ist jetzt `max(slot_len,
  note.size)`, weiterhin durch die Dateigröße begrenzt.
- `deaktiviert` bleibt als **Namenslücke** (NameID 107) bestehen, ist aber kein
  fehlender Wert: Der Rohwert `2026-11-19 21:15` wird gelesen und exportiert.

## 9. W0: Notes-API-gestützter Export/Reimport

Umgesetzt in `scripts/notes-import.ps1` und `scripts/verify-w0.ps1`; ausschließlich
auf Kopien. Ablauf:

1. `nsf-lens export` erzeugt JSON aus `corpus/v2/pristine`.
2. Notes öffnet eine Kopie der Quelle, legt mit `CreateCopy` ein leeres Ziel-NSF
   an und schreibt pro Exportdokument ein neues Dokument über `CreateDocument`,
   `ReplaceItemValue` und `Save(true,false,false)`.
3. `db.Compact()` ist Teil des Commits: Ohne diesen Schritt war das Ziel zwar
   innerhalb derselben Notes-Instanz sichtbar, aber ein unabhängiger Parser sah
   die neuen Dokumente noch nicht.
4. Ein **frisches** Notes-COM-Oracle liest das Ziel; `verify-w0.ps1` vergleicht
   jedes importierte Feld gegen den Export, unabhängig vom Rohparser.

Unterstützter Umfang in v0: eindeutige Business-Felder (Name beginnt nicht mit `$`)
mit effektivem Typ Text, Textliste oder Zahl. Rich-Text, Binär-/Objektfelder,
Zeit/Ranges, doppelte Namen und namenlose Felder werden gezählt und nicht
stillschweigend verändert.

| | App-A | App-B |
|---|---:|---:|
| erzeugte Dokumente | 41 | 20 |
| importierte Felder | 512 | 300 |
| davon Text / Textliste / Zahl | 397 / 6 / 109 | 202 / 0 / 98 |
| per Notes COM zurückgelesen und exakt verglichen | **512/512** | **300/300** |
| Save-Fehler | 0 | 0 |
| übersprungene Systemfelder (`$…`) | 89 | 43 |
| übersprungene nicht unterstützte Typen | 34 (32 Rich-Text, 2 Number-Range) | 13 (5 Time, 6 Unknown, 2 Rich-Text) |
| übersprungene doppelte Namen | 20 | 11 |
| übersprungene namenlose Felder | 6 | 0 |

Die Ziele sind also aus Sicht von Notes vollständig für die importierte Teilmenge.
Nach dem in Abschnitt 10 beschriebenen Decoder stimmt auch die Rohparser-Ausgabe
dieser Ziele mit dem Notes-Oracle überein: App-A 505 Business-Werte
gematcht, 0 Abweichungen, 7 fehlende Namen; App-B 298 gematcht, 0
Abweichungen, 2 fehlende Namen. W0 bleibt ein **Notes-API-Reimport**, kein
bytegenauer Writer; die Feldwerte sind jetzt aber auch roh korrekt.

Reproduktion:

```powershell
$tool = '.\target\release\nsf-lens.exe'
& $tool export corpus\v2\pristine\App-A.nsf --output out\export-v2-App-A.json
Copy-Item corpus\v2\pristine\App-A.nsf corpus\v2\w0\source-App-A.nsf -Force

powershell -NoProfile -STA -File scripts\notes-import.ps1 `
  -ExportJson (Resolve-Path out\export-v2-App-A.json).Path `
  -SourceNsf (Resolve-Path corpus\v2\w0\source-App-A.nsf).Path `
  -TargetNsf (Join-Path $PWD 'out\w0\target-App-A.nsf') `
  -ReportJson (Join-Path $PWD 'out\w0-import-App-A.json')

# Ziel separat öffnen; Notes verändert die Oracle-Kopie:
Copy-Item out\w0\target-App-A.nsf corpus\v2\w0-oracle\target-App-A.nsf -Force
powershell -NoProfile -STA -File scripts\notes-oracle.ps1 `
  -DatabasePath (Resolve-Path corpus\v2\w0-oracle\target-App-A.nsf).Path `
  -AllItems -Json | Set-Content out\oracle-w0-App-A.json -Encoding utf8

.\scripts\verify-w0.ps1 -SourceExport out\export-v2-App-A.json `
  -TargetOracle out\oracle-w0-App-A.json `
  -ImportReport out\w0-import-App-A.json
```

Die Dateinamen im Beispiel sind entsprechend für App-B zu ersetzen; die
ausgeführten Ergebnisse liegen lokal in `out/` (`export-v2-*.json`,
`oracle-v2-*.json`, `w0-import-*.json`, `oracle-w0-*.json`, `w0-verify-*.json`).

## 10. Nibble-Schicht: Ursache der Roh-/API-Abweichung geklärt

### 10.1 Kontrolliertes Experiment

Mit `Lotus.NotesSession` wurde über `GetDbDirectory("").CreateDatabase(path, $true)`
eine neue ODS-55-Datenbank ohne Design und ohne Formeln angelegt. Ein Dokument
erhielt Text-, Zahlen- und Listenfelder per `ReplaceItemValue`, danach
`Save(true,false,false)` und `db.Compact()`. Bereits dieses Minimal-NSF zeigte den
Effekt: Der Text `Beispieltext` stand roh als `Safhbearbeiter` in der Datei,
Notes COM las aber nach einem **neuen Prozess auf einer separaten Kopie**
weiterhin `Beispieltext`. Ein identischer zweiter Lauf ergab dasselbe Ergebnis.

Ein 12.000-Byte-Mustertext lieferte 20 Byte-Abweichungen. Alle 20 lagen bei
`absolute_offset % 512 == 0x42` (Blockgröße 512 Byte). Ein drittes, frisch
geschriebenes 12.000-Byte-Feld zeigte nach einem Edit über Notes sofort die
Verschiebung: Der geänderte Wert begann acht Byte später, die Abweichungen lagen
weiterhin bei absoluten Offsets `k*512 + 0x42`. In einem frischen Textmatrix-NSF
hatten alle 23 betroffenen Blöcke im Byte `0x42` denselben neuen unteren Nibble-
Wert, während die oberen Nibbles mit dem Originaltext übereinstimmten. Das ist
keine zufällige Bitkorruption und keine Verschlüsselung des ganzen Werts.

### 10.2 Regel und Implementierung

Pro Summary-Bucket gilt (Größe `S` in Byte, `N = S / 512`):

- Der erste Block ist der normale Bucket-Header. Für jeden folgenden Block `p`
  (`1 <= p < N`) steht bei `base + p*512 + 0x42` im hohen Nibble das originale
  hohe Nibble; das niedrige Nibble ist der bucketweite Schlüsselwert.
- Die Originalnibbles stehen als Tabelle in den letzten `ceil(N/2)` Bytes des
  Buckets, **gepackt zwei pro Byte (hoch-/niedriges Nibble) und in umgekehrter
  Blockordnung**. Für Block `p`: `entry = bucket[S-1-(p>>1)]`; bei geradem `p`
  kommt das Original aus `entry >> 4`, bei ungeradem `p` aus `entry & 0x0F`.
- Das restaurierte Byte ist `(stored & 0xF0) | original_low`.
- Die Tabelle ist durch `footer_size` gedeckt (z. B. 8 Byte bei 8 KiB, 62 Byte
  Tabellenanteil bei 62 KiB Bucket mit `footer_size=64`); die Slot-Tabelle liegt
  davor und bleibt unverändert.

Bestätigungen:

- Die Tabelle enthielt für das Muster-NSF die erwarteten 23 Originalnibbles
  einschließlich der drei Positionen, an denen Original und Schlüssel zufällig
  gleich waren (deshalb nur 20 sichtbare Byteänderungen). Nach einem Edit durch
  Notes war die Tabelle konsistent neu geschrieben.
- Gezielte Änderungen an anderen Bytes im selben Block (Positionen 0, 2, 60,
  64, 65, 67, 68, 70, 76, 81, 128, 256, 384, 510, 511) änderten das untere
  Nibble bei `0x42` nicht. Das ist mit einer Blockprüfsumme über alle Bytes
  unvereinbar und passt zur per-Bucket-Tabelle.
- Änderung des Originalbytes an Position `0x42` änderte das rohe Byte nur im
  hohen Nibble; die Tabelle wurde nach Notes-Edit mit dem neuen Originalnibble
  geschrieben. Eine manuelle Änderung des Schlüsselnibbles führte dagegen zu
  `DbMarkCorrupt(Bucket is corrupt), File=dbbktbuf.c`: Notes prüft die
  Nibble-Schicht also als Integritätsbedingung.

Implementiert in `crates/nsf-core/src/bucket.rs`:
`descramble_bucket_nibbles(file, bucket_offset)` prüft Signatur, Größe,
Footer und Tabellenlänge, arbeitet nur auf einer veränderlichen Kopie und zählt
geänderte Bytes. `Database::open` besitzt seither eine private `Vec<u8>`-Kopie
des Eingabepuffers und wendet die Funktion auf alle `summary_bucket_offsets` an;
ungültige Buckets bleiben unverändert. Die öffentliche API bleibt rein lesend.
Zwei neue Unit-Tests decken die Wiederherstellung und die ablehnende
Footerprüfung ab.

### 10.3 Messung vor/nach der Decodierung

| Metrik | vorher | nachher |
|---|---:|---:|
| UNIDs exakt (von 61) | 58 | **61** |
| Business-Werte matched | 793 / 818 | **812 / 818** |
| Business-Werte mit Wertabweichung | 19 | **0** |
| Business-Werte nur mit fehlendem Namen | 6 | 6 |
| verifizierte Notes (17 lesbare Fixtures) | 7.184 | **7.235** |
| Dokumentklassen-Notes | 2.518 | **2.539** |
| Notes mit vollständigem Item-Walk | 7.184 / 7.184 | **7.235 / 7.235** |
| CD-Notes / CD-Records | 2.555 / 273.912 | **2.609 / 284.893** |
| HTML-Felder / Rich-Text-Felder | 2.351 / 8.498 | **2.451 / 8.698** |
| eingebettete Bilder / Bytes | 2.406 / 12.478.019 | **2.465 / 12.770.427** |

Die 7 als ASCII-Fold-Treffer gezählten Business-Werte sind die bekannte
Nicht-ASCII-Grenze: Notes liefert einen Unicode-Buchstaben, der Reader zeigt
mehrere Ersatzpunkte für dessen Multibyte-Bytes. Sie sind keine Roh-/API-
Abweichung mehr. `compare-oracle.ps1` weist dafür jetzt `ascii_fold_matches`
separat aus. Die 6 fehlenden Namen bleiben die bereits bekannte
BDB/UNK-Lücke (`deaktiviert`, NameID 107). Drei kombinierte Systemfeld-
Abweichungen in App-A und sechs in App-B betreffen `$MIMETrack`/
`$UpdatedBy`-Metadaten, die Notes beim Öffnen ergänzt bzw. umschreibt.

## 11. W1: Nibble-Encoder, Roundtrip und In-Memory-Edit

### 11.1 Encoder

`scramble_bucket_nibbles` in `crates/nsf-core/src/bucket.rs` ist das Gegenstück zu
`descramble_bucket_nibbles`. Aus einem decodierten Bucket:

1. wird das Originalnibble jedes Folgblocks in die rückwärts gepackte Tabelle
   geschrieben;
2. wird der untere Nibble jedes Folgeblocks (und des Schlüsselplatzhalters im
   ersten Block) auf die gewählte Schlüsselnibble gesetzt;
3. bleiben hohe Nibbles, Header, Footer und alle übrigen Bytes unverändert.

Die Funktion validiert den Schlüssel (`0..=15`), Größe, Footer und Tabellenlänge
und ändert bei Fehlern nichts. Neue Tests in `bucket.rs` prüfen vier Blöcke mit
verschiedenen Originalnibbles, Tabellenpackung, die Rückkehr zum Ausgangszustand
und die Ablehnung ungültiger Schlüssel. Der Testlauf umfasst jetzt **21
Unit-Tests**.

### 11.2 Bytegenauer Roundtrip

Die neue Workspace-Crate `crates/nsf-writer` (getrennt von der stabilen
`nsf-lens`-CLI) bietet `reencode_nibble_layer`, ein Beispiel `reencode` und die
private Funktion `encode_buckets`. Eingabe ist die von `Database` bereits
decodierte Kopie; die Ausgabe ist ein neuer Puffer.

Ausgeführt mit dem Release-Build:

- **22/22 Rohinputs** ergaben nach decode → reencode eine byte-identische Datei
  (SHA-256 gleich): 16 lesbare Fixtures, die beiden Anwendungs-Snapshots sowie
  vier Minimal-/Experimentdateien.
- Mit **erzwungenem Schlüssel 5** für `minimal1.nsf`: unser Parser liest
  `Beispieltext` nach der Decodierung; ein frischer Notes-COM-Prozess auf einer
  Kopie liefert dieselben Feldwerte und keine Korruptionsmeldung.
- Mit **erzwungenem Schlüssel 7** für die vollständige App-A (2.101.248
  Byte, 7 Summary-Buckets): frisches Notes-COM-Oracle öffnet 41 Dokumente; der
  Feldvergleich gegen das Quell-Oracle bleibt bei 41/41 UNIDs, 512 Business-
  Treffern, 0 Wertabweichungen und 6 fehlenden Namen. Notes akzeptiert also
  konsistente beliebige Schlüsselnibbles.
- Gegenprobe vorher: Eine absichtlich geänderte Schlüsselnibble ohne passende
  Tabelle quittiert Notes mit `DbMarkCorrupt(Bucket is corrupt)`.

### 11.3 In-Memory-Edit und Notes-Gegenprobe

`nsf-writer::edit_text_field_same_length` sucht ein eindeutiges Textfeld in der
decodierten Kopie, ersetzt gleich lange ASCII-Bytes und re-encodiert danach die
Nibble-Schicht. Getestet mit `out/minimal/minimal1.nsf` (Note `0x8F6`, Feld
`TextF`):

| Änderung | geänderte Bytes | unser Parser | Notes COM (frischer Prozess, Kopie) |
|---|---:|---|---|
| `Beispieltext` → `Xachbearbeiter` | 1 | `Xachbearbeiter` | `Xachbearbeiter` |
| `Beispieltext` → `Saxhbearbeiter` | 2 | `Saxhbearbeiter` | `Saxhbearbeiter` |

Die zweite Änderung trifft absichtlich das Byte bei Offset `0x42` des Blocks:
Nebst dem Datenbyte ändert der Encoder die Tabellennibble. Notes öffnet die
Kopie, liefert das neue Textfeld und auch nach erneutem Öffnen in einem weiteren
frischen Prozess denselben Wert. Die Datei bleibt für den Parser mit 3
verifizierten Notes / 1 Dokument lesbar.

### 11.4 Einordnung

Das ist die W1-**Roundtrip- und Editierschicht** auf einer decodierten Kopie:
kein neuer beliebiger Inhalt, keine Änderung von Längen/Deskriptoren, keine
eigenständige Serialisierung von Information2, Superblock, BDB, RRV-Bucket oder
neuen Summary-Buckets. W2 (neue NSF von Grund auf, freie Buckets/Bitmaps) bleibt
daher der nächste, noch nicht umgesetzte Schritt. Der bestehende `nsf-lens`-CLI
bleibt read-only; die `nsf-writer`-Beispiele schreiben nur in neue Pfade und
überschreiben nie die Quelle.

### 11.5 W2a: seed-basierter Minimal-Prototyp

`scripts/create-minimal-seed.ps1` legt über Notes COM ein kleines ODS-55-NSF mit
einem Dokument an (Textfelder, drei Zahlen, eine Textliste). Das ist bewusst nur
ein von Notes erzeugter **Seed**, kein eigener Container. Das Beispiel
`nsf-writer/examples/seed_variant.rs` wendet auf dessen decodierte Kopie mehrere
W1-Operationen an:

1. `TextA`: `Aktiv` → `Test1` (gleich lang);
2. `TextE`: `Synthetic` bleibt unverändert (bereits im anonymisierten Seed);
3. `TextF`: `Beispieltext` → `Testbearbeiter` (trifft die Tabellennibble);
4. `NumberA`: `2.0` → `42.0` über `edit_number_field` (8 IEEE-754 Bytes).

Aus 327.680 Seed-Bytes wurden 327.680 Ausgabebytes mit **10 geänderten Bytes**;
unser Parser liest die neue Datei mit 4 Einträgen, 1 verifizierten Note und
einem Dokument. Ein frischer Notes-COM-Prozess liefert `TextA=Test1`,
`TextE=Synthetic`, `TextF=Testbearbeiter`, `NumberA=42` ohne
Korruptionsmeldung. Ein zweiter frischer Prozess auf derselben Oracle-Kopie
liefert weiterhin ein Dokument und `TextF=Testbearbeiter`, `NumberA=42`.

**Einordnung:** Das validiert die Schreibkette auf einer Kopie sowie den
Nibble-korrekten Zahl-/Text-Edit. Es ist kein from-zero-W2-Container: Der Writer
erzeugt keine Superblöcke, BDB, RRV-Buckets, Summary-Buckets, Slot-Tabellen oder
Note-Records neu und verwaltet keine freien Buckets/Bitmaps. Genau diese
strukturelle Serialisierung bleibt als W2 offen. Auch Textlisten und Time-Werte
wurden nicht mutiert (die Seed-Textliste bleibt lesbar, aber unverändert).

### 11.6 W2b: eingebettetes Minimal-Template

Der Notes-COM-Seed aus 11.5 ist in `crates/nsf-writer/templates/minimal1.rle.hex`
als hexadezimale RLE-Datei (18.048 Zeichen; 9.024 gepackte Bytes für 327.680
Rohbytes) eingebettet. Das Format ist ein eigener, trivialer Strom:
`0xFF, value, u32le length` für Wiederholungen und `literal_len (1..127), bytes`
für Literale. `nsf-writer::template::embedded_seed_bytes` expandiert ihn mit
vollständigen Längenprüfungen; `synthetic_minimal_database` wendet die
W1-Text-/Zahloperationen im Speicher an.

Das Beispiel `generate_minimal <neue-datei.nsf>` benötigt **weder eine externe
Seed-Datei noch einen Notes-COM-Aufruf zur Laufzeit**. Aus dem Crate allein
entsteht eine 327.680-Byte-ODS-55-Datei mit SHA-256-Präfix
`ADA90393755465EE…`. Unser Parser meldet 4
Einträge / 1 verifizierte Note / 1 Dokument. Ein frischer Notes-Prozess öffnet
die neue Datei mit einem Dokument und liest `TextA=Test1`, `TextE=Synthetic`,
`TextF=Testbearbeiter`, `NumberA=42`; keine Korruptionsmeldung. Zwei neue Tests
in `nsf-writer` prüfen Expansion/Parsen und Determinismus (23 Tests insgesamt).

Nach einem Datenschutz-Audit wurde die Vorlage neu erzeugt: Der vorherige
Notes-Seed enthielt in den komprimierten Superblock-Metadaten einen lokalen Pfad
und in Klartextfelddaten einen Benutzernamen. Die aktuelle Vorlage wurde über
einen temporären Laufwerksbuchstaben erzeugt, die Namen durch generische
Testwerte ersetzt und auf komprimierte Metadaten geprüft. Die früheren
Git-Objekte mit der alten Vorlage wurden aus der `main`-Historie entfernt.

**Grenze bleibt:** Der Notes-COM-erzeugte Seed steckt als Ressource im Crate.
Der Generator schreibt keinen Container von Grund auf, sondern expandiert und
mutiert eine validierte Vorlage. W2 im engeren Sinn (alle Containerstrukturen
aus typisierten Objekten neu serialisieren, Allocations/Bitmaps/RRV selbst
anlegen) ist weiterhin offen.

## 12. W2 from-zero: erste Bausteine

Der erste eigene Serialisierer für den from-zero-Weg ist ein **CX-Literal-
Encoder** in `crates/nsf-core/src/cx.rs`:

- `compress_cx_literals(data)` schreibt einen gültigen CX-Strom im Modus 7 mit
  `0 + 8 Bit`-Literalen und demselben Endmarker wie der Reader. Er komprimiert
  nicht; die Ausgabe ist `9 Bit pro Eingabebyte + Marker`.
- `compress_cx_chain_literals(data)` verpackt ihn in die length-prefixierte
  Kettenform für Superblock- und BDB-Bodies.
- Zwei neue Unit-Tests prüfen Roundtrips über `decompress_cx` und
  `decompress_cx_chain` für leere, kurze, binäre und 1-KiB-Eingaben.

Die Crate hat damit 23 Core-Tests plus 2 Template-Tests. Der Encoder ist nur ein
Baustein: **W2 from-zero ist noch nicht erzeugt.** Als Nächstes fehlen die
strukturellen Serialisierer für Datei-Header/Info2, Superblock-Body mit
Summary-Bucket-Karte, BDB/UNK, RRV-Buckets, Summary-Bucket mit Slot-Tabelle und
Nibble-Schicht, Note-Record sowie die Bitmap-/Freispeicherverwaltung. Erst wenn
diese aus eigenen Rust-Datenstrukturen eine neue Datei erzeugen und Notes sowie
der eigene Parser sie akzeptieren, ist dieses Ziel erreicht.

### 12.1 Erste Header-Serialisierer

`crates/nsf-writer/src/container.rs` serialisiert nun die vom Reader bekannten
Header-Felder in eigene Puffer:

- Datei-Header + DBINFO-Kern (128 Byte) + Information2 (124 Byte) aus
  `DbHeader`/`Info2`;
- den 100-Byte-Superblock-Header aus `Superblock`;
- Parser-Roundtrips für alle drei sind getestet.

Der Superblock-Header des frischen Notes-Seeds ist mit dem Serialisierer
**byte-identisch** (100/100 Bytes). Beim Datei-/DBINFO-Header bleiben
**63 Bytes** in der Vorlage nicht modelliert: Notes speichert dort weitere
DBINFO-Erweiterungsfelder außerhalb der 128 vom Reader gelesenen Kernbytes.
Diese Bytes werden ausdrücklich **nicht** aus der Vorlage kopiert; sie müssen in
einer nächsten Runde aus dem Format definiert und serialisiert werden. Die
Header-Serialisierer sind daher Zwischenstand, noch keine fertige from-zero-Datei.

Ergänzend serialisiert `serialize_rrv_bucket` moderne RRV-Buckets aus
`initial_rrv_identifier` und einer Liste von `RrvLocation`-Einträgen: 32-Byte-
Header, 8-Byte-Einträge, Sicherheits-/Lückenmarker und XOR-32-Prüfsumme über den
gesamten Eintragsbereich. Ein Test speist beide RRV-Buckets des Seeds in die
vorhandenen Reader-Strukturen ein und vergleicht die neu erzeugten mit den
geparsten Einträgen. Die leere Slot-Darstellung ist dabei logisch gleichwertig
(Null-Slots im Serialisierer vs. Freigabe-Marker in der gewachsenen Vorlage);
der Prüfsummenwert wird aus den erzeugten Bytes neu berechnet und vom Reader
akzeptiert.

Stand der Tests: 23 Core-Tests plus 5 Writer-Tests = **28 Unit-Tests**.

### 12.2 BDB-Serialisierer

`serialize_bdb` erzeugt aus einem `Bdb`-Modell ein eigenes gespeichertes BDB:
RRV-Bucket-Deskriptoren, UNK-Einträge (Textoffset, Länge, Typ, Klasse), die
Texttabelle der Feldnamen sowie einen literal-only CX-Body. Ein Test liest das
BDB des Seeds, serialisiert es neu und parst es mit `Bdb::parse_modern`; das
Modell ist einschließlich aller UNK-Namen und Deskriptoren gleich, und der
literal-komprimierte Body passt in den 4096-Byte-Slot. Header-Zusatzfelder
(Zeitstempel/Checksummen), die `Bdb` nicht modelliert, bleiben darin bewusst
null. Stand: 23 Core-Tests plus 6 Writer-Tests = **29 Unit-Tests**.

### 12.3 Einfacher Run-CX-Encoder

> Überholt durch Abschnitt 21.3: Notes liest solche Ströme nicht. `compress_cx`
> ersetzt den Run-Encoder.

`compress_cx_runs` und `compress_cx_chain_runs` in `nsf-core::cx` erweitern den
Literal-Encoder um CX-Backreferences mit Abstand 1 für Folgen von mindestens drei
gleichen Bytes (maximal 257 Byte je Lauf). Der Test umfasst leere, kurze, lange
Null- und `0xAA`-Läufe und gemischte Daten; alle werden über `decompress_cx`
bzw. `decompress_cx_chain` exakt zurückgelesen. Das ist noch kein allgemeiner
LZ-Kompressor, aber ein nützlicher Baustein für überwiegend mit Null gefüllte
Superblock-/BDB-Bereiche. Stand: 24 Core-Tests plus 6 Writer-Tests =
**30 Unit-Tests**.

### 12.4 Vollständiger Superblock-Block

`serialize_superblock` setzt Header, run-komprimierten CX-Body und Footer
(XOR-32-Prüfsumme) zu einem Superblock aus einem unkomprimierten Body zusammen.
Der Test nimmt den Body des frischen Seeds, baut den Block neu und liest ihn mit
`Superblock::parse`, `decompress_cx_chain` und `SuperblockFooter::parse` zurück;
Body und Prüfsumme stimmen überein. Der Test validiert den eigenen Parser, nicht
die Notes-Akzeptanz eines neu erzeugten Gesamtcontainers (die noch fehlt). Der
run-CX-Encoder verkleinert vor allem Nullregionen, ist aber noch kein
allgemeiner LZ-Kompressor. Stand: 24 Core-Tests + 7 Writer-Tests =
**31 Unit-Tests**.

### 12.5 Note-Header-Serialisierer

`serialize_note_header` schreibt die vom Reader modellierten Felder eines
64-Byte-kompakten oder 100-Byte-vollen Note-Headers (Signatur, Größe, RRV-ID,
OIDs/Zeiten, Flags, Klasse, Item-/Responseanzahl, Non-Summary-Identifier/Größe
sowie Access/Creation/Parent/Folder-Felder). Ein Test serialisiert die Header
der Notes aus dem Seed und vergleicht sie nach `NoteHeader::parse_modern`.
Reservierte Lückenbytes werden dabei bewusst null gesetzt. Stand: 24 Core-Tests
+ 8 Writer-Tests = **32 Unit-Tests**.

## 13. Kontrollierte C-API-Diffs (Notes 9.0.1 SDK / Notes 14.5 Runtime)

Mit portablem MSVC, `NotesInitExtended(argc, argv)` und `argv[1]=C:\HCL\Notes\notes.ini` wurden native Proben gebaut. `NSFDbCreate(path, 0xFF01, TRUE)` erzeugte eine 327.680-Byte-ODS-55-Datei. `NSFNoteCreate` + `NSFItemSetText("TextA","Hallo")` + `NSFItemSetNumber("NumberA",42)` + `NSFNoteUpdate(0)` liefen fehlerfrei; die Datei blieb zunaechst 327.680 Byte. Erst ein frischer Notes-COM-Prozess flushte sie auf 458.752 Byte.

Drei Snapshots (A leer, B nach C-API-Note, C nach Notes-Flush) wurden verglichen:

| Feld | A | B | C |
|---|---:|---:|---:|
| frischer Superblock-Slot | 0 @ 0x800 | 1 @ 0xF800 | 1 @ 0xF800 |
| write_count | 2 | 5 | 9 |
| summary_descriptor_pages | 0 | 1 | 1 |
| number_of_summary_buckets | 0 | 1 | 1 |
| body uncompressed | 22946 | 35248 | 35253 |
| data_note_identifier_table_size | 18 | 18 | 23 |
| data_rrv_position | 0 | 1232 | 1232 |
| BDB write_count | - | 3 | 6 |
| BDB UNK names | - | 3 | 12 |

Geaenderte Bytes: A->B 5.936 (204 Runs), B->C 3.877 (649 Runs), A->C 9.155 (793 Runs). Vor dem Flush sind neue Summary/BDB/RRV-Strukturen bereits angelegt. Nach Flush ergaenzt Notes insbesondere UNK-Feldnamen und Data-Note-Identifier-Tabelle. Bitmap-Groesse (4096) und number_of_bitmaps (1) bleiben konstant.

Geaenderte fruehe Header-Werte (32 Bit LE, Offset 0x18 usw.) wurden als Rohwerte erfasst; die Zuordnung zu benannten DBINFO-Erweiterungsfeldern ist noch offen. Die C-API-Note traegt nach dem Flush Klassenbyte 0x0000/Flags 0x0206; `NSFNoteSetInfo(_NOTE_CLASS)` und `NSFNoteGetInfo` lieferten in-memory 1, gespeichert blieb die Klasse 0. Ein `"Form"`-Feld aenderte daran nichts.

Snapshots und Proben liegen ignoriert unter `out/capi`; Repository-Tests bleiben unveraendert bei 32.

### 13.1 Zuordnung der geaenderten DBINFO-Felder

Die fruehen geaenderten Headerwerte (Datei-Offset = DBINFO-Offset + 6) lassen sich teilweise sicher zuordnen: `0x18` entspricht DBINFO+18 `available_non_data_rrv_id` (A=274, B=278, C=314); `0x3e` DBINFO+56 `data_rrv_position` (0 -> 1232); `0x42` DBINFO+60 `first_data_rrv_id` (0 -> 2294); `0x46` DBINFO+64 `available_data_rrv_id` (0 -> 2298); `0x68` DBINFO+98 Zahl der allozierten RRVs (3 -> 5 -> 14); `0x70` DBINFO+106 Non-Bucket-Allokationen (13 -> 16 -> 24). Die DWORDs bei `0x22` und `0x88` sind Timedates und entsprechen der Bucket-Modifikationszeit. Weitere geaenderte Woerter (`0xac`, `0x15c`, `0x1c4`, `0x2ec`, `0x3b6`, `0x3d4`) sind noch nicht benannten DBINFO-Erweiterungsfeldern zuzuordnen.

## 14. Summary-Bucket-Slot-Enumerierung (Parser-Fix)

Die C-API-Serie mit Notes-Flush zeigte: Notes COM meldete drei Dokumente, unser Parser nur zwei. Die Note-IDs 0x8F6/0x8FA/0x8FE waren im Daten-RRV-Bucket bei 0x4D000 als FFFFFFFF-Tombstones vorhanden. Der Summary-Bucket 0x4B000 enthielt jedoch fuenf Slots, darunter die drei DOCUMENT-Records (Klasse 0x0001) korrekt. `Database::enumerate_notes` durchsucht nun zusaetzlich die Slot-Tabellen aller Summary-Buckets aus der Descriptor-Karte, ueberspringt per RRV-Identifier bereits gemeldete Records und ordnet neue Records als BucketSlot mit Bucket-/Slot-Index ein. Regression am Snapshot shared-3.nsf: Enumeration 12 Eintraege, 5 verifizierte Notes (3 DOCUMENT), Notes COM 3 Dokumente. Der Seed bleibt bei 4 Eintraegen/1 DOCUMENT. Die oeffentlichen Statistiken `bucket_slot_entries` und `rrv_entries` zaehlen die zusaetzlich entdeckten Summary-Slots mit.

### 14.1 Allocation-Bitmap aus Serienexperiment

> Geklärt in Abschnitt 21.2: Der Bereich ist die Allocation-Bitmap, seine Lage
> folgt aus dem Superblock-Header.

In den geflushten shared-1..3-Bodies liegt bei Body-Offset 0x2032 ein 4096-Byte-Bereich. Nullbits (0 = belegt, 1 = frei) wachsen mit jeder geflushten C-API-Note: 316 -> 377 -> 437, mit neuen strukturierten Runs 193-222/224-225/227-255 bzw. 257-286/289/291-319. Die ersten Runs (0-7, 9-127, 129-158, 161-191) bleiben konstant. Das bestaetigt den Bereich als Allocation-Bitmap-Kandidaten und die Semantik 0=belegt/1=frei. Die genaue Zuordnung der ca. 60 zusaetzlichen Bloecke pro C-API-Note zu Summary/RRV/Log-Strukturen sowie die Ableitung der Startadresse aus allgemeinen Headerfeldern bleiben offen.

## 15. Systematische Matrix frischer C-API-Datenbanken

Je Fall wurde eine neue Datenbank per NSFDbCreate angelegt, per C-API Note(s) gesetzt, von frischem Notes COM geoeffnet/geflusht und anschliessend verglichen. Variiert wurden Notenanzahl (0,1,2,3), TextA-Laenge (5,100,500,2000,5000,20000; 50000 wurde von NSFNoteUpdate mit Fehler 561 abgelehnt), NumberA und Form.

- Dokumente/verifizierte Notes wachsen mit der Notenanzahl wie erwartet.
- Der bisherige Kandidat bei Body-Offset 0x2032 ist widerlegt: die geflushte leere DB hat 1419 Nullbits, mit 1 Note nur 188; Textlaenge/Number/Form aendern die Bits nicht, nur die Notenanzahl (188/249/309). Das ist keine allgemeine Allocation-Bitmap.
- Ein zweiter 2048-Byte-Bereich ab Body-Offset 0x30B0 korreliert dagegen stark mit der Textmenge: Nullbits 427 (Laenge 5/100/500), 459 (2000), 523 (5000), 643 (20000). Der wachsende Nullbit-Run endet bei 431 -> 463 -> 527 -> 655; bei 20000 wird er durch freie Luecken 312-319 geteilt. Bei 2/3 Noten ohne geaenderte Textmenge bleibt er 427; Number/Form aendern ihn nicht. Das ist ein deutlich besserer Allocation-Bitmap-Kandidat, die Abbildung der Bitpositionen auf Dateibloecke ist aber noch offen.

Rohdaten: out/capi/matrix/*.pre.nsf, *.post.nsf, *.sbbody und *.oracle.json (ignoriert).

### 15.1 Erweiterte systematische Matrix (Feldanzahl, Feldname, Fuellbyte, Saves, Update, Delete)

Rund 62 frische C-API-Datenbanken in mehreren Familien, jeweils eigener Pfad und Notes-COM-Flush:

- Textlaengen 0..32000 (20 Faelle): alle erfolgreich bis 32000; Superblock-Body-Groesse, Summary-Bucket-Zahl, Non-Summary-Zahl und Log-Groesse bleiben konstant.
- Feldanzahl 1/2/4/8/16/32 bei gleicher Gesamttextmenge: UNK-Tabelle waechst 12->74, der Nullbit-Kandidat 0x30B0 bleibt konstant 427; nichtleere Dateibloecke wachsen 813->829.
- Feldnamen TextA/Body/Subject/Form/Title/X/VeryLongCustomFieldName/$Body: 0x30B0 bleibt 427.
- Fuellbytes A/B/Space/FF bei Laenge 3000: 0x30B0 bleibt 459 (nur Textmenge zaehlt).
- Saves 1/2/3/5: 0x30B0 bleibt 427, obwohl nichtleere Bloecke zunehmen.
- Notes 4/5 mit Textlaenge 200: 0x30B0 bleibt 427; Notes COM zaehlt korrekt 4/5 Dokumente.
- Update 1000->1000 / 5000->1000: z30b0 bleibt 427 bzw. 523 (Schrumpfen senkt nicht). Update 1000->5000: 427 (obwohl TextA gespeichert 5000 Byte hat). Update 1000->20000: Datei waechst auf 524288, number_of_summary_buckets 1->2, body bleibt 35253, z30b0=675.
- Delete einer 1000-Byte-Note: docs=0, z30b0 bleibt 427. Delete einer 10000-Byte-Note: bleibt643.
- Summary-Deskriptor-Free-Zaehler: largest_free/second_largest_free aendern sich mit Textlaenge (z.B. 3/26 bei5, 4/50 bei2000, 5/106 bei4000, 6/116 bei32000), aber nicht mit Feldanzahl (3/22 vs3/19).

Fazit: 0x30B0 ist weder eine einfache globale Allocation-Bitmap (Feldanzahl/Notes erhoehen Belegung ohne Bit-Aenderung) noch eine reine Textzaehlung (Update 1000->5000 bleibt427, Schrumpfen bleibt523). Es koennte ein High-Water-/Bucket-Allokationszustand sein. Die exakte Semantik bleibt offen; Parser bleibt experimentell.

### 15.2 Automatisierte Fenster-Suche ueber Body und gesamte Datei

Ein praefixsummenbasierter Scan aller 2048-Byte-Fenster (Schritt 1 im Superblock-Body, Schritt 256 in der physischen Datei) suchte nach monoton mit der Textlaenge wachsenden Nullbitzahlen (Laengen 5/1000/1500/2000/3000/4000/8000/12000/20000/32000). Im Body lieferten grosse Bereiche um 0x1000–0x1475 zwar grosse Spannen, aber nicht-monotone Werte (Textbytes bzw. deren Kompression). Kein physisches 2048-Byte-Fenster der Datei war ueber die vier Laengen 5/2000/5000/20000 monoton. Der einzige klar monoton steigende Body-Kandidat bleibt 0x30B0 (427/459/523/643). Ein neuer unabhaengiger Bitmap-Fund ergab sich nicht.

### 15.3 DBCLASS-Symbole aus nsfdb.h und Klassenexperiment

Das SDK-Header nsfdb.h enthaelt u.a. DBCLASS_BY_EXTENSION=0, DBCLASS_NOTEFILE=0xFF01, DBCLASS_TEMPLATEFILE=0xFF04, GIANTNOTEFILE=0xFF05, HUGENOTEFILE=0xFF06, ONEDOCFILE=0xFF07, OBJSTORE=0xFF0C, V4NOTEFILE=0xFF0E, V85NOTEFILE=0xFF12, V9NOTEFILE=0xFF13. Mit NSFDbCreate(dbcclass) getestet: auto/FF01/FF04 erzeugen 327680-Byte ODS55 mit Flags 0x4240; V85 -> ODS51, V9 -> ODS52; mehrere alte Klassen (ONEDOC/GIANT/HUGE/V4) liefern ODS20/0x0240 mit bdb_position=768; DBCLASS_OBJSTORE schlaegt bei NSFDbOpen mit Fehler 5000 fehl. Die Klasse ist also ein weiterer Header-Flags-Treiber, liefert aber keinen neuen ODS55-Konstruktor. Zusaetzlich im Header vorhandene DBCREATE_* Flags (z.B. NO_FREE_OVERWRITE, FORM_BUCKET_OPT, DISABLE_TXN_LOGGING, MAINTAIN_LAST_ACCESSED, IS_MAILBOX, LARGE_UNKTABLE) koennten gezielt einzelne DBINFO-Flags setzen und sollen in einem weiteren Experiment getestet werden.

### 15.4 DBCREATE_*-Flags

Mit NSFDbCreateExtended wurden frische DBs fuer DBCREATE_LOCALSECURITY, OBJSTORE_NEVER, MAX_SPECIFIED, NORESPONSE_INFO, NOUNREAD, NO_FREE_OVERWRITE, FORM_BUCKET_OPT, DISABLE_TXN_LOGGING, MAINTAIN_LAST_ACCESSED, IS_MAILBOX und LARGE_UNKTABLE getestet. Ergebnis: alle erfolgreichen Varianten lieferten 327680-Byte-ODS55-Dateien mit database_class 0xFF01 und database_flags 0x4240 wie die Basis; DBCREATE_LOCALSECURITY schlug mit Fehler 6402 fehl. Die Flags veraendern die geparsten Header-Flags also nicht unmittelbar; moegliche Ablage in weiteren DBINFO-Feldern oder Wirkung erst nach Notes-Flush bleibt offen.

### 15.5 DBCREATE-Flags nach Notes-Flush

Die mit NSFDbCreateExtended erzeugten Leerdatenbanken (11 erfolgreiche Flags) wurden anschliessend von frischem Notes geoeffnet/geflusht. Alle wurden 458752 Byte gross, body 31152, database_flags 0x4240, BDB write_count4, summary_buckets1, non_summary_buckets0, docs0. Nach Entfernung der Zeitstempel-/DBID-Rauschen treten zwischen opt_none und jeder Flag-Variante nur 6 geaenderte Bytes in 3 kleinen Bereichen (0x4,0xe,0xe4) auf. Kein Flag hinterlaesst also bei leerer DB eine sichtbare Layout-/Body-Aenderung; Wirkung (falls vorhanden) muesste erst bei Note-/Template-Operationen geprueft werden.

### 15.6 Systematische Auswertung des HCL-C-API-Doku-Repos und NSFDbSpaceUsage

Das offizielle Repo HCL-TECH-SOFTWARE/domino-c-api-docs wurde nach references/domino-c-api-docs geklont (2756 Dateien). docs/reference enthaelt Data, Func und Symb; Symb hat 767 Markdown-Seiten. Ein automatischer Schluesselwort-Scan (bitmap, bucket, alloc, free, dbinfo, rrv, superblock, descriptor, block, summary, compress, note_class, noteid, space, size, object, blockid, sequence) ergab z.B. 16 bitmap-, 5 bucket-, 25 alloc-, 23 free-, 3 dbinfo-, 8 rrv-, 26 block-, 29 summary-, 25 space-, 106 size-, 74 object-Treffer. Geprueft wurden u.a. RRV_xxx (nur RRV_ALIGNMENT/RRV_DELETED, keine Layoutdoku), OBJECT_xxx, ODS-Typen, DBCREATE_xxx, DBCOMPACT_xxx, UPDATE_xxx, OPEN_xxx, NSF_INFO_SIZE. Neue vielversprechende Funktion: NSFDbSpaceUsage (liefert echte Allokations-/Freispace-Zahlen).

Messung mit eigenem C-Programm ueber Notes 14.5: alloc+free ist stets 458752. Beispiel: Textlaenge5 alloc=393472 free=65280; Laenge1000 alloc=394496 free=64256; 5000 alloc=398592 free=60160; 20000 alloc=413696 free=45056; 32000 alloc=425728 free=33024. Feldanzahl1 alloc=394496, Feldanzahl32 alloc=395264. Die Werte belegen echte allokierte Bytes, aber keiner der bisherigen Nullbit-Zaehler (0x2032, 0x30B0) entspricht ihnen direkt (z.B. 427 Nullbits vs. 393472/256=1537 belegte 256-Byte-Bloecke). Weitere moegliche Symbol-Hebel: UPDATE_NOCOMMIT/UPDATE_NOSTUB, OPEN_SUMMARY/OPEN_CANONICAL, DBCOMPACT_RECOVER_SPACE_ONLY/ENABLE_FORM_BKT_OPT, NSFDbSpaceUsageScaled.

### 15.7 NSFDbSpaceUsageScaled und Fensterabgleich

NSFDbSpaceUsageScaled liefert Granularitaet 256 Byte. Gemessene allokierte/freie Granule: Laenge5 1537/255, 1000 1541/251, 2000 1545/247, 5000 1557/235, 20000 1616/176, 32000 1663/129, fields1 1541/251, fields32 1544/248; Summe stets 1792 (=458752/256). Eine Suche ueber alle Startpositionen des Superblock-Body nach Fenstern der Breiten 224,256,512,1024,2048,4096, deren Nullbitzahl exakt den free- bzw. allocated-Granulen ueber sechs Laengen entspricht, fand keinen Treffer. Die bisherigen Body-Kandidaten sind also keine einfache 1-Bit-pro-256-Byte-Granule-Allocation-Bitmap.

### 15.8 DBCOMPACT-Symbolflags

Auf Kopien einer 458752-Byte-DB mit geloeschter langer Note wurden NSFDbCompactExtended-Optionen getestet: 0 (base), DBCOMPACT_RECOVER_SPACE_ONLY=0x400000, DBCOMPACT_RECOVER_ALL_SPACE=0x4000000, ENABLE_FORM_BKT_OPT=0x20000, NO_INPLACE=0x100, NO_INDEXES=1. base/RECOVER_ONLY/RECOVER_ALL blieben 458752 (Aenderungen 0/18/27 Bytes), form_bkt und no_inplace meldeten Zielgroesse393216, Datei blieb aber458752 (viele Body-Aenderungen), noindexes wurde327680. RECOVER_SPACE_ONLY aenderte nur 18 Bytes: u.a. DBINFO-Checksummen/Zeiten, Superblock-Header/Body Bytes bei 0x25e0/0x115e0/0x40012/0x40038/0x400fc; RECOVER_ALL 27 Bytes. Die Bitmap-Korrektur allein veraendert also wenige Bytes in mehreren Kopien/Orten; kein vollstaendiges Bitmap-Verstaendnis, aber ein stark eingegrenzter Differenzfall.

#### 15.8.1 RECOVER_SPACE_ONLY: Dekompilierte Bodies unveraendert

Die dekomprimierten Superblock-Bodies von base, recover_only und recover_all sind byteidentisch (35248 Bytes). Die 18 bzw. 27 geaenderten Rohbytes liegen also nur in Superblock-Headern/Versionskopien, DBINFO-Feldern und wenigen BDB-Header/Body-Bytes (0x40012/0x40038/0x400fc). Die Bitmap-Korrektur allein aendert den eigentlichen Superblock-Body nicht; fruehere Kandidatenfenster im Body koennen daher nicht die bei DBCOMPACT_RECOVER_SPACE_ONLY korrigierte Bitmap sein. Das veraendert die Suchrichtung: die physische Allocation-Bitmap koennte eine separate Struktur ausserhalb des Superblock-Body sein, die beim normalen Flush/Compact nur an wenigen Stellen (Header/BDB) gespiegelt wird.

### 15.8.2 Normalisierter RECOVER_SPACE_ONLY-Vergleich ueber fuenf DB-Zustaende

Wichtig: Ohne OPTION=0-Normalisierung der Baseline entstehen grosse Zeit-/Reencoding-Diffs. Nachdem sowohl base als auch recover_only aus derselben Quelle mit NSFDbCompactExtended(option0) bzw. RECOVER_SPACE_ONLY behandelt wurden, zeigt jeder der fuenf Zustaende (empty, len5000, del_short, del_long, grow20) exakt 26 geaenderte Bytes. Gemeinsame Offsets umfassen 0x2ec, 0x33a/0x33b, 0x37a-0x381, 0x802/0x803/0x83c, 0xf802/0xf803/0xf83c; zusaetzlich wenige zustandsabhaengige Bytes in den komprimierten Superblock-Bereichen (z.B. 0xad9/0xada, 0x2847/0x2848). Eine zweite Recovery sowie RECOVER_ALL erzeugen grosse Diffs gegen die Baseline (Reencoding/Zeit), daher nicht direkt als Bitmap-Signal verwertbar. Die dekomprimierten Bodies bleiben fuer RECOVER_ONLY unveraendert; die 26 Bytes betreffen Header-/Kompressionsbytes.

### 15.8.3 Byte-Deutung der 26 Recovery-Differenzbytes (empty, normalisiert)

Rohwerte base->recover_only: 0x2EC 0x10->0x0E (unbenannter DBINFO-Zaehler); 0x33A/33B Timedate-Anteil; 0x37A-0x381 acht auf Null gesetzte Bytes eines Timedate-/Reservedfelds; 0x802/803 und 0xF802/803 Superblock-Modifikationszeit; 0x83C 0x10->0x0E und 0xF83C 0x0E->0x0C Superblock-write_count-Kopien; 0xAD9/ADA und 0xFAD9/FADA Bytes im komprimierten Superblock-Body. Im BDB-Slot0 bei 0x3F000: Header-Offset0x12/13 Timedate, Header-Offset0x38/39 Wert 0xB346->0xB4E6 (unbenannt), komprimierte Bytes 0xEB/EC. Die uebrigen Aenderungen sind also Zeit-/Kopier-/Zaehlerbytes, keine sichtbare Bitmap im Body. Der unbenannte DBINFO-Zaehler 0x2EC und das BDB-Feld 0x38 sind konkrete Kandidaten fuer kuenftige Header-Parser.

### 15.8.4 Cross-State-Validierung der unbekannten Felder

In fuenf Zustaenden (empty, len5000, del_short, del_long, grow20) aendert RECOVER_SPACE_ONLY: Header-DWORD 0x2EC jeweils um -2 (16->14,21->19,17->15,17->15,18->16); Superblock-write_count der beiden Kopien ebenfalls um -2 (jeweils der hoehere und der niedrigere). Header-0x2EC ist also ein weiterer Schreibzaehler (um 2 versetzt zur hoechsten Superblockkopie). Das BDB-Feld Header-Offset0x38 aendert sich nur im jeweils aktiven BDB-Slot: empty/grow20 Slot0 (0x3F000) von45894->46310 bzw45328->46532; len5000/del_short/del_long Slot1 (0x40000) von45323->46512,45536->46258,45153->46766. Es ist ein slot-lokaler Zustands-/Pruefwert, kein globaler Bitmapzaehler. Header-Timedate 0x33A aendert wie erwartet. Diese Felder sind damit fuer weitere Parser-Modellierung lokalisiert.

## 16. Korrekturen und COM-Vergleich aller Note-Klassen (2026-12-22)

Snapshot: aktuelle Dateien von App-A und App-B, kopiert und nur als Kopie mit
Notes geöffnet. Beide haben Info2-Trailer 0 und gültige RRV-Buckets; der
Notes-seitige Compact nach dem Abschalten der Verschlüsselung ist enthalten, ein
weiterer ist nicht nötig. Die SHA-256 der Originale blieben unverändert.

### 16.1 Letzter Feldname fehlte in jeder modernen Datei

Die „Namenslücke“ aus Abschnitt 8 und 10 (`deaktiviert`, NameID 107) war **kein
Merkmal der Datei, sondern ein Lesefehler**: Die Textlänge im BDB-Header enthält
die vier Präfixbytes nicht, der Leser schnitt den Text deshalb vier Bytes zu früh
ab. Betroffen war der letzte Name in allen geprüften modernen BDBs, im Korpus 848
Feldvorkommen. Der BDB-Serialisierer enthielt denselben Fehler, weshalb der
eigene Roundtrip ihn nicht zeigen konnte. Der neue Test liest die von Notes
geschriebene Vorlage. Unbenannt bleibt nur NameID 707 in `bookmark.nsf/.ntf`.

### 16.2 LMBCS

`scripts/lmbcs-oracle.ps1` lässt Notes selbst (`nnotes.dll!OSTranslate`) die
Unicode-Zeichen bis U+1FFFF nach LMBCS und zurück übersetzen. Der Decoder stimmt
bei **129.023 von 129.023** Zeichen überein (`lmbcs_check`). Die Einzelbyte-
Tabellen sind Messwerte, die CJK-Gruppen kommen aus `encoding_rs`; nur der
CP950-Nutzerbereich wird gesondert berechnet, weil der Web-Standard dort andere
Zeichen vorsieht. U+1FFFF ist die Messgrenze, nicht die Grenze des Decoders.

### 16.3 Verkürzte Itemlisten

Die bisherige Aussage „100 % vollständige Item-Walks“ war **zu optimistisch**.
Passte ein Wert nicht zur Typheuristik, probierte der Leser kürzere Itemtabellen,
bis eine unauffällig aussah, und meldete dann `complete`. Bei 100 Korpus-Notes
änderte die Korrektur die Itemliste, z. B. von 1 auf 22 Items.

Messung über alle Notes (`walk_coverage`): Nach Header, Tabelle und Werten bleiben
bei modernen Records 0–3 oder 8–11 Byte, vereinzelt 6–7. Eine verkürzte Tabelle
wird jetzt nur akzeptiert, wenn sie den Record so weit erklärt; die im Header
genannte Anzahl gilt, wenn sie es tut, auch bei ungewöhnlichen Werten.

### 16.4 Ergebnis

| Vergleich mit Notes COM | Ergebnis |
|---|---|
| App-A, Werte | 568/568, 7/7 Zeiten, 41/41 UNIDs |
| App-B, Werte | 333/333, 5/5 Zeiten, 20/20 UNIDs |
| Itemnamen im Korpus, 8.622 Notes | 8.271 identisch |
| … COM blendet Objekt-Items aus / fasst gleichnamige zusammen | 338 |
| … vom Leser als unaufgelöst gemeldet (`alog4.ntf`) | 13 |
| … unerklärt | 0 |

Der Itemvergleich prüft Namen und Reihenfolge, **nicht die Werte** der
Design-Notes. Nicht wertverglichen sind auch Rich-Text-, MIME-, Objekt- und
Bereichswerte. Der Korpus zählt inzwischen 8.625 Notes statt 7.235, weil seit
Abschnitt 14 auch Slots gefunden werden, die über die RRV-Einträge fehlten.

Das Oracle selbst hatte zwei Fehler: COM wandelt MIME beim Zugriff um und meldet
dann Items, die nicht gespeichert sind (jetzt `ConvertMime = $false`), und die
Ausgabe lief über die OEM-Codepage (jetzt UTF-8). Die ASCII-Toleranz im
Vergleichsskript ist entfernt.

## 17. Dateianhänge (2026-12-22)

### 17.1 Testdatei mit bekanntem Inhalt

`scripts/create-attachment-seed.ps1` lässt Notes 17 bekannte Dateien je einmal mit
Kompression 0, 1 und 2 anhängen: leer, 1 und 2 Bytes, 4.095–4.097 und
65.535–65.537 Bytes, Nullbytes, Text, Zufall, gemischt (2,7 MB), ein Programm
(3 MB) und ein Dateiname mit Umlauten. Kleine und nicht komprimierbare Dateien legt
Notes trotzdem unkomprimiert ab. Der Leser liefert **51 von 51 bytegleich** zurück.

### 17.2 Vergleich mit Notes

`scripts/attachments-oracle.ps1` lässt Notes (`NSFNoteExtractFile`) jedes
`$FILE`-Item **aller** Notes einer Kopie extrahieren und vergleicht NoteID, Größe
und SHA-256. Übersehene Anhänge würden also auffallen.

| Datenbank | Notes | Leser | gleich |
|---|---:|---:|---:|
| Testdatei | 51 | 51 | 51 |
| App-A | 18 | 18 | 18 |
| App-B | 2 | 2 | 2 |
| `bookmark.nsf` | 65 | 65 | 65 |
| `bookmark.ntf` | 65 | 65 | 65 |
| `mail145.ntf` | 7 | 7 | 7 |
| 13 weitere Fixtures | 0 | 0 | – |
| **Summe** | **208** | **208** | **208** |

LZ1 kommt außerhalb der Testdatei viermal vor (je zwei in App-A und App-B),
Huffman dreimal (`mail145.ntf`).

Der erste Lauf zeigte bei App-A drei und bei App-B sechs zusätzliche Dateien von
Notes. Sie sind **nicht als Anhang gespeichert**: Notes wandelt MIME-Items beim
Öffnen um und gibt Teile mit unbekanntem Typ (hier serialisierte Java-Objekte und
MessagePack) als `$FILE` aus. Mit `OPEN_RAW_MIME` entfallen sie. Dateien, die nur
in MIME-Teilen stecken, liest `attachments` seit Abschnitt 18.

50 Notes (48 in App-B, je eine in `bookmark.nsf` und `log.ntf`) öffnet Notes nicht
(Status `0x0225`, gelöscht); der Leser meldet dort keine Anhänge.

### 17.3 Verschlüsselte Dokumente

Nach `Encrypt()` auf einer Kopie der Testdatei meldet der Leser alle **51 von 51**
Dateien als verschlüsselt. Die erste Fassung hielt `ITEM_SEAL` für das Kennzeichen
und lehnte damit jeden Anhang ab; siehe `docs/format-notes.md`.

### 17.4 Robustheit

Zurückgegeben wird eine Datei nur, wenn SHA-1 und Länge der gespeicherten Daten,
die Originalgröße und bei Huffman die Bytesumme stimmen. Die 684 Fälle des
Smoke-Tests lesen jetzt auch alle Anhänge, dazu kommen 20.000 Zufallseingaben für
die Decoder: 0 Panics.

### 17.5 Offen

- ~~Dateien in MIME-Teilen.~~ Erledigt, siehe Abschnitt 18.
- Objektsignatur `0x0007` älterer Datenbanken: kein Testfall vorhanden.
- Über DAOS ausgelagerte Anhänge: kein Testfall vorhanden.

## 18. MIME (2026-12-22)

### 18.1 Testdatei mit bekanntem Inhalt

`scripts/create-mime-seed.py` erzeugt 16 Mails: drei Zeichensätze, HTML,
Alternativen, verschachtelte Teile, Dateien bis 3 MB (auch leer und mit Umlauten),
lange Texte, eine weitergeleitete Mail, gleiche Dateinamen, viele Kopffelder.
`scripts/create-mime-seed.ps1` importiert sie mit Notes und legt fünf weitere
Dokumente über COM an.

| Prüfung | Ergebnis |
|---|---|
| Teile gegen die Originalmails (Typ, Name, Inhalt) | 32/32 |
| Texte gegen die Originalmails (UTF-8, ISO-8859-1, Windows-1252) | 20/20 |
| Betreffzeilen gegen die Originalmails | 16/16 |

Bei Textteilen zählt der Vergleich Zeilenenden nicht.

### 18.2 Vergleich mit Notes

`scripts/mime-oracle.ps1` lässt Notes die MIME-Teile durchlaufen und decodieren.
Verglichen werden NoteID, Item, Typ, Größe und SHA-256.

| Datenbank | Notes | Leser | gleich |
|---|---:|---:|---:|
| Testdatei | 50 | 50 | 50 |
| App-A | 3 | 3 | 3 |
| App-B | 6 | 6 | 6 |

Die neun Teile in App-A und App-B sind Programmdaten (serialisierte Java-Objekte,
MessagePack), keine Dateien. Die übrigen Fixtures enthalten keine MIME-Items.

Mail-Kopffelder wie Absender, Betreff und Datum gab der Leser vorher als Bytemüll
aus. Jetzt stimmen in der Testdatei 190/190 Werte und 16/16 Zeiten mit Notes
überein. App-A (568/568), App-B (333/333) und die Anhänge (208/208) sind
unverändert.

### 18.3 Verschlüsselte Mails und ein Fehler bei der Itemzuordnung

Nach `Encrypt()` auf einer Kopie werden alle 62 verschlüsselten MIME-Items als
solche gemeldet. Der Lauf deckte zwei ältere Fehler auf, durch die
**Werte falschen Items zugeordnet** und die Notes trotzdem als vollständig gelesen
gemeldet wurden:

- Das Non-Summary-Objekt kann in ungenutzten Bytes enden. Der Leser nahm an, dass
  es genau so lang ist wie die Werte.
- Eine kleine Seitenzahl wurde in einer langen Note für eine Position gehalten.

Danach stimmen auch hier 190/190 Werte und 37/37 Zeiten. Lässt sich ein Layout
nicht bestätigen, meldet der Leser jetzt `layout_not_confirmed`. In den 8.625 Notes
des Korpus kommt das nicht vor, und kein Wert hat sich dort geändert.

### 18.4 Robustheit

Der Smoke-Test liest jetzt auch MIME: 684 Fälle im Korpus und 76 mit den beiden
MIME-Dateien, dazu 20.000 beschädigte MIME-Items: 0 Panics.

### 18.5 Offen

- Gemeinsam genutzte Objekte (Flag 8) und Teile vom Typ 4: kein Testfall vorhanden.
- HTML-Items mit 76 führenden Nullbytes gibt `export` als Rohwert aus.

## 19. Rich-Text (2026-12-22)

### 19.1 Gefundene Fehler

- Absätze wurden nie erkannt: Der Leser suchte `0x6D` (`CDDECSFIELD`) statt `0x81`
  und brach stattdessen nach jedem Textlauf um.
- Er las das Non-Summary-Objekt als einen einzigen Strom statt je Item.
- **Komprimierte Werte** (Flag `0x8000`) wurden ohne Meldung als Rohbytes
  ausgegeben. Im Korpus betrifft das nur `mail145.ntf`. Das Format wurde an
  1.230 Wertpaaren (gespeichert und von Notes entpackt) bestätigt.
- `show` nannte gelesene Werte „not resolved“, wenn sie im Note-Record liegen.

### 19.2 Testdatei mit bekanntem Inhalt

`scripts/create-richtext-seed.ps1` legt zehn Dokumente an: Umlaute und andere
Schriften, Stilwechsel, Umbrüche, eine Tabelle, ein Text aus 4.000 Absätzen
(sieben Items), ein leeres Feld und vier Bilder (GIF, JPEG, PNG). Eine zweite Kopie
wurde mit `ncompact -c -n -v` komprimiert.

| Prüfung | unkomprimiert | komprimiert |
|---|---:|---:|
| Texte gegen die Vorgabe | 10/10 | 10/10 |
| Bilder gegen die Vorgabe (SHA-256) | 4/4 | 4/4 |

Umbrüche am Textende zählen bei diesem Vergleich nicht.

### 19.3 Vergleich mit Notes

`scripts/richtext-oracle.ps1` lässt Notes die CD-Records aller Rich-Text-Items
durchlaufen und den Text umwandeln. Verglichen wird je Item, mit SHA-256 über alle
Records, in den 18 Korpusdateien und beiden Testdateien, für alle Notes-Klassen:

| Prüfung | Items |
|---|---:|
| verglichen | 10.023 |
| CD-Records bytegleich | 10.023 |
| Text zeichengleich | 9.118 (davon 1.631 nicht leer) |
| Text nur in Leerraum verschieden | 905 |
| Text sonst verschieden | 0 |

Alle 905 Abweichungen betreffen Felder mit Tabellen: 811 Items enthalten selbst
Tabellen-Records, bei den übrigen 94 (15 Masken) beginnt die Tabelle in einem
anderen Item desselben Felds. Notes füllt Tabellen mit zusätzlichen Tabulatoren
und Umbrüchen auf; das wird nicht nachgebildet.

Nicht verglichen: 50 Notes, die Notes nicht öffnet, und neun Notes in
`alog4.ntf` mit Werten, die der Leser als ungelesen meldet (Abschnitt 16).

`scripts/images-oracle.ps1` exportiert die Notes als DXL und vergleicht jedes Bild:

| Prüfung | Bilder |
|---|---:|
| in DXL enthalten | 2.761 |
| davon bytegleich gelesen | 2.761 |
| zusätzlich gelesen | 513 |

Die zusätzlichen Bilder stehen in Items `$ImageData0000` bis `$ImageData0007`, die
der DXL-Vergleich nicht erfasst. Ihre Records sind bytegleich mit Notes, und Größe
und Segmentzahl passen zum Header.

Alle 23 Dateiverweise im Text nennen eine Datei, die an derselben Note hängt.

### 19.4 Regression

Werte (568, 333, 190), Anhänge (208/208) und MIME (59/59) sind unverändert. Von
8.863 Notes unterscheiden sich 294 vom vorigen Stand, alle in `mail145.ntf` und nur
in komprimierten Items (1.422 Werte). Robustheit: 684 Fälle im Korpus, 152 mit den
vier Testdateien und 20.000 beschädigte CD-Ströme, 0 Panics.

### 19.5 Offen

- Stile, Links, Abschnitte und alte Notes-Bitmaps (`0x95` bis `0x98`) werden nicht
  ausgewertet.

## 20. Non-Summary-Buckets und Rohwerte aller Items (2026-12-22)

### 20.1 Befund

In `alog4.ntf` fehlten Werte von 13 Notes. Sie liegen in einem Non-Summary-Bucket;
die Adresse nennt Bucket und Slot statt einer Seite. Unter 148 lokalen Dateien
haben sieben weitere HCL-Vorlagen (alle ODS 43) solche Buckets, zusammen sind es
46. Sie wurden als Testdaten kopiert. Alle 163 Slot-Adressen führen zu einem
Objekt mit passender Größe und RRV-ID.

Notes 14.5 legt solche Buckets beim Zurückstufen (`ncompact -c -R`) auf ODS 43
nicht an. Eine Datei mit mehrseitiger Bucket-Karte ließ sich deshalb nicht
erzeugen; dieser Fall wird gemeldet und nicht geraten.

### 20.2 Rohwerte aller Items

`scripts/items-raw-oracle.ps1` hasht jeden Itemwert so, wie Notes ihn im Speicher
hält. Das deckt auch Formeln, Aktionen und andere Typen ab, die der bisherige
Wertevergleich überspringt, und alle Notes-Klassen.

| Prüfung | Ergebnis |
|---|---:|
| Datenbanken | 25 |
| verglichene Notes | 9.042 |
| Items bytegleich | 152.258 |
| Items mit anderem Wert | 0 |
| nur in Notes vorhanden | 0 |
| nur vom Leser gezeigt | 164 |

Die 164 Items sind Objektverweise, die Notes ausblendet (in den neuen Dateien alle
`$ViewContainer`). 51 Notes öffnet Notes nicht.

Der Vergleich zeigte einen kleinen Fehler: Bei Typen ohne eigene Behandlung blieb
das Typwort am Wert. Betroffen waren sechs Items mit übersetztem LotusScript
(`0x0014`) und Platzhalter ohne Wert (`0x0000`). `export` gab deshalb 1.227 leere
Felder als `00 00` aus; sie sind jetzt leer.

### 20.3 Weitere Prüfungen

- Rich-Text der sieben neuen Dateien: 353/353 Items mit gleichen CD-Records, Text
  in acht Items mit Tabellen nur im Leerraum verschieden; 62/62 Bilder bytegleich.
  Auch in `alog4.ntf` werden jetzt alle Rich-Text-Items gelesen und stimmen überein.
- Von 8.863 Notes des bisherigen Korpus ändern sich nur die 13 aus `alog4.ntf` und
  die oben genannten leeren Felder. Werte (568, 333, 190) und MIME sind
  unverändert.
- Der Writer schreibt die Nibble-Schicht auch für diese Buckets zurück: 28 von 28
  lesbaren Dateien sind nach dem Roundtrip bytegleich.
- Robustheit: 684 Fälle im Korpus, 266 mit den neuen Dateien, 152 mit den früheren
  Testdateien, 0 Panics.

## 21. Schreiben: Werte beliebiger Länge (2026-12-22)

`nsf_writer::set_field` ersetzt einen Text, eine Textliste oder eine Zahl in einem
vorhandenen Dokument. Das Ergebnis ist immer eine neue Datei. Geprüft ist nur ODS 55;
andere Versionen werden abgelehnt.

### 21.1 Text nach LMBCS

`encode_lmbcs` erzeugt dieselben Bytes wie Notes: **129.023 von 129.023** Zeichen und
**60.000 von 60.000** zufällig gemischte Zeichenketten sind gleich
(`scripts/lmbcs-oracle.ps1`, `scripts/lmbcs-strings-oracle.ps1`, `lmbcs_check`).

### 21.2 Verwaltungsdaten

- **Allocation-Bitmap:** In 15 Dateien sind alle bekannten Strukturen als belegt
  markiert. `set_field` belegt keine neuen Seiten; die Bitmap bleibt gleich.
- **Freiplatz der Buckets:** Die Formel stimmt für 578 Buckets aus 23 Dateien.
- **Superblock-Body:** Die Aufteilung geht in 24 Dateien genau auf.
- **RRV:** Der aktuelle Daten-RRV-Bucket steht im Superblock. Der Leser benutzt ihn
  jetzt; an den 8.863 Notes des Korpus ändert das nichts.

### 21.3 Superblock-Kompression

Notes meldete zuerst „Super block corrupt“ und „Bitmap checksum incorrect“. Ursachen
waren eine Endmarke, die Notes nicht schreibt, und Rückverweise, die Notes anders
liest als unser Decoder. Die drei Regeln in den Formatnotizen gelten für alle 67.409
Rückverweise aus 50 echten Strömen. Seitdem kommt keine Meldung mehr.

### 21.4 Ansichten

Geänderte Werte waren sofort richtig lesbar, Ansichten zeigten aber die alten. Die
Gegenprobe mit einer von Notes geänderten Datei zeigte die neuen; der Test war also
gültig. Es fehlte die Zeit des neuesten Dokuments im Dateikopf (`0x88`). Sie stimmt in
allen 19 geprüften Dateien mit der neuesten Dokumentzeit überein.

`nupdall` sah die Änderungen schon vorher, sofern die Bucket-Zeiten stimmten. Das Log
geänderter Notes war dafür nicht nötig, wird aber wie von Notes geführt.

### 21.5 Vergleich mit Notes

Zufällige Änderungen in einer Testdatei mit 120 Dokumenten
(`scripts/create-edit-seed.ps1`, `edit_many`, `scripts/check-edits.ps1`):

| Änderungen | in anderen Bucket verschoben | kein Platz | Werte gleich | alte Ansichtseinträge |
|---:|---:|---:|---:|---:|
| 80 | 2 | 0 | 72/72 | 0 |
| 400 | 10 | 199 | 134/134 | 0 |
| 800 | 11 | 552 | 149/149 | 0 |

`nfixup -F -V` meldet in keiner der drei Dateien einen Fehler. Notes konnte danach je
50 Dokumente anlegen und eines löschen; die geänderten Werte blieben gleich. Nach
`ncompact -c` stimmten sie ebenfalls. (Bei der ersten Datei lief `ncompact` vor dem
Anlegen, weil parallel gestartete Notes-Programme sich störten.)

`edit_sample` ändert Textfelder in Kopien vorhandener Datenbanken:

| Prüfung | Ergebnis |
|---|---:|
| Datenbanken | 5 |
| geänderte Felder | 273 |
| Notes in diesen Dateien | 2.805 |
| andere Items verändert (eigener Leser) | 0 |
| Items bytegleich zwischen Notes und Leser | 51.019 |
| Items mit anderem Wert | 0 |
| nur vom Leser gezeigt | 69 |

Die 69 Items sind die Objektverweise aus Abschnitt 20.2, unverändert gegenüber den
Originalen. Eine Note öffnet Notes auch im Original nicht.

### 21.6 Regression

- 68 Tests, `clippy` ohne Hinweise.
- 8.863 Notes des Korpus: Items und Werte unverändert. Rohwerte der acht weiteren
  Vorlagen ebenfalls.
- Nibble-Roundtrip: 27 von 27 lesbaren Dateien bytegleich.
- Robustheit: 988 Fälle, 0 Panics.

### 21.7 Grenzen

- Ohne Platz in einem vorhandenen Bucket wurde die Änderung abgelehnt; in einer vollen
  Testdatei traf das über die Hälfte der Versuche. Behoben in Abschnitt 23.
- Abgelehnt werden auch verschlüsselte, signierte, komprimierte und mehrfach
  vorhandene Felder sowie Werte außerhalb des Note-Records.
- Andere Feldtypen und neue Felder fehlen noch. Neue Dokumente: Abschnitt 22.
- `$UpdatedBy` und `$Revisions` werden nicht fortgeschrieben. Replikation und
  Volltextindex sind nicht geprüft.
- Notes-Programme bei Prüfungen nur nacheinander starten. Parallel gestartet meldete
  eines „Shared Memory from a previous Notes/Domino run“ und brach ab.

## 22. Schreiben: neue Dokumente (2026-12-22)

`nsf_writer::create_document` legt ein Dokument mit Texten, Textlisten und Zahlen an.
Auch hier entsteht immer eine neue Datei, und nur ODS 55 wird angenommen.

### 22.1 Was Notes beim Anlegen ändert

Vergleich einer Datei vor und nach dem Speichern über COM:

- Bucket, Bucket-Karte, RRV-Eintrag und Log wie in Abschnitt 21,
- Liste der Dokument-IDs im Superblock,
- drei Zähler und zwei Zeiten im Dateikopf, dazu der Zähler `0x336` (Abschnitt 27),
- das Verzeichnis der Universal-IDs.

Unser Ergebnis ändert dieselben Stellen im selben Sinn. Nicht nachgebildet ist ein
Zähler (`0x2EC`), den Notes bei jeder Sitzung erhöht.

### 22.2 Verzeichnis der Universal-IDs

Die Hashfunktion ergab sich aus 189 Dokumenten, denen Notes gezielt gewählte
Universal-IDs gab. Sie trifft für **9.010 von 9.010** Einträgen aus 26 Dateien zu. In
neun Dateien stimmt außerdem jeder Eintrag mit der Originator-ID im Note-Header überein.

Dabei fiel ein Fehler in `set_field` auf: Es ließ Folgenummer und -zeit im Verzeichnis
und die Folgenummer des Items auf dem alten Stand. Beides wird jetzt fortgeschrieben.

### 22.3 Vergleich mit Notes

`edit_many` legt Dokumente an und ändert dazwischen zufällig Felder, auch in den neuen
Dokumenten. Geprüft werden Werte, Ansicht und die Suche über die Universal-ID:

| Ausgangsdatei | angelegt | Werte gleich | alte Ansichtseinträge |
|---|---:|---:|---:|
| 120 Dokumente | 28 von 40 | 196/196 | 0 |
| 60 davon gelöscht | 63 von 150 | 361/361 | 0 |
| ebenso, danach `ncompact` | 7 von 80 | 112/112 | 0 |
| zwei Lücken in der ID-Liste | 30 von 30 | 150/150 | 0 |

Abgelehnt wurde nur mangels Platz im Bucket. `nfixup` fand keine Fehler. Notes legte
danach 50 Dokumente an, löschte eines und kompaktierte; die Werte blieben gleich.

Der erste Durchgang zeigte zwei falsche Werte: Listeneinträge, die nur aus einem
Zeilenumbruch bestehen. Notes speichert sie anders; der Writer jetzt auch.

`edit_sample` in Kopien von sieben vorhandenen Datenbanken:

| Prüfung | Ergebnis |
|---|---:|
| geänderte Felder | 250 |
| angelegte Dokumente | 113 |
| andere Items verändert (eigener Leser) | 0 |
| Items bytegleich zwischen Notes und Leser | 55.088 |
| Items mit anderem Wert | 0 |
| Dokumente über die Universal-ID gefunden | 1.271 von 1.271 |

`nfixup` meldete nichts. 49 Notes öffnet Notes nicht, dieselben wie in den Originalen;
die 83 nur vom Leser gezeigten Items sind die bekannten Objektverweise. Das jeweils
neueste Dokument ließ sich in Notes ändern und erneut speichern.

74 Tests laufen durch, darunter einer mit zufällig beschädigten Dateien. Der Leser ist
in diesem Schritt unverändert.

### 22.4 Grenzen

- In diesem Schritt wurden keine Seiten belegt. Abgelehnt wurde, wenn kein Bucket Platz
  hatte, wenn die Verzeichnisseite der Universal-ID voll war (acht von 25 Versuchen in
  `log.nsf`) oder wenn der RRV-Bucket voll war. Behoben in Abschnitt 23.
- Feldnamen mussten in der Datenbank schon vorkommen (behoben in Abschnitt 24). Namen
  mit `$` sind gesperrt; neue
  Dokumente haben deshalb kein `$UpdatedBy`.
- Datumswerte (behoben in Abschnitt 25), Rich-Text (Abschnitt 26), Anhänge und
  Antwortdokumente fehlen.
- Eine Datenbank, die noch nie ein Dokument enthielt, wurde abgelehnt (behoben in
  Abschnitt 26).
- Replikation und Volltextindex sind nicht geprüft.

## 23. Schreiben: neuer Platz (2026-12-22)

`set_field` und `create_document` belegen jetzt selbst Platz. Die Regeln stammen aus
Dateien, in die Notes schrittweise Dokumente schrieb, bis die jeweilige Struktur voll
war: Summary-Buckets und ihre Karte, Bitmaps, Daten-RRV-Buckets mit BDB sowie Seiten im
Verzeichnis der Universal-IDs. Das Ergebnis steht in `docs/format-notes.md`.

### 23.1 Gefundene Fehler

- **Prüfsumme im BDB-Header:** Sie war falsch berechnet. Notes ignorierte den Block und
  meldete „RRV container header was invalid“.
- **Zweite Seite der Bucket-Karte (Leser):** Der Leser rechnete die Kartenlänge nur für
  eine Seite richtig aus. Außerdem war die Nibble-Schicht der ausgelagerten Seite
  unbekannt; er riet Bucketpositionen aus Nachbareinträgen. Beides ist ersetzt.
- **Zweite Seite der Bucket-Karte (Writer):** Der erste Versuch ließ das Nibble des
  ersten Sektors aus. Notes öffnete die Datei mit allen 12.210 Dokumenten, aber
  `nfixup` ließ davon nur 267 übrig. Notes' eigene Dateien blieben dabei vollständig.
  Nach der Korrektur bleiben alle 12.210 erhalten.

### 23.2 Vergleich mit Notes

`edit_many` legt Dokumente an und ändert dazwischen zufällig Felder. Danach laufen
`nfixup`, der Wertevergleich und, wo angegeben, der Vergleich der Ansicht. Dann legt
Notes 50 Dokumente an, löscht eines und kompaktiert, und alles wird erneut geprüft:

| Ausgangsdatei | angelegt | Änderungen | Werte gleich, vorher und nachher | alte Ansichtseinträge |
|---|---:|---:|---:|---:|
| 120 Dokumente, neue RRV-Buckets | 1.500 | 300 | 7.611/7.611 | 0 |
| Hälfte der Dokumente gelöscht | 700 | 200 | 3.565/3.565 | 0 |
| ebenso, danach `ncompact` | 80 | 300 | 517/517 | 0 |
| Texte bis 12.000 Zeichen, drei Bitmaps | 900 | 500 | 4.651/4.651 | nicht geprüft |
| 540 Buckets, die Karte wird voll | 450 | 87 | 2.336/2.336 | nicht geprüft |
| Karte hat schon zwei Seiten | 200 | 198 | 1.194/1.194 | nicht geprüft |

Kein Versuch wurde mehr mangels Platz abgelehnt.

`edit_sample` in Kopien von sieben vorhandenen Datenbanken, 250 geänderte Felder und
1.350 neue Dokumente:

| Prüfung | Ergebnis |
|---|---:|
| andere Items verändert (eigener Leser) | 0 |
| Items bytegleich zwischen Notes und Leser | 86.247 |
| Items mit anderem Wert | 0 |
| Dokumente über die Universal-ID gefunden | 2.508 von 2.508 |

`nfixup` meldete nichts. Die 83 nur vom Leser gezeigten Items sind die bekannten
Objektverweise, und 49 Notes öffnet Notes nicht, beides wie in Abschnitt 22. Das jeweils
neueste Dokument ließ sich in Notes erneut speichern.

### 23.3 Größengrenzen

Gemessen durch Speichern über COM und verglichen mit
[HCLs Liste der Grenzen](https://help.hcl-software.com/notes/14.5.0/client/fram_limits_of_notes_r.html):

| Grenze | gemessen | laut HCL |
|---|---|---|
| Wert eines Felds | 32.767 Byte mit Typkennung | 32 KB |
| Summary-Daten je Dokument | 63 KB gespeichert, 64.000 Byte abgelehnt | 64 KB |

HCL nennt höhere Werte für Datenbanken, in denen die Grenze für Summary-Daten auf 16 MB
angehoben ist. Der Writer bleibt auch dort bei den kleineren.

### 23.4 Weitere Prüfungen

- 80 Tests laufen durch. Einer beschädigt Dateien zufällig, auch in den Strukturen, die
  jetzt mitwachsen; es gibt keinen Absturz.
- Export von 18 Testdatenbanken vor und nach der Änderung am Leser: 8.863 Notes,
  0 Unterschiede.
- Byte-Roundtrip: 16 von 18 Dateien gleich. Die anderen beiden sind alte, verschlüsselte
  Fassungen von App-A und App-B, deren Buckets nicht lesbar sind.

### 23.5 Grenzen

- Das Verzeichnis der Universal-IDs wächst bis 512 Einträge, das reicht für etwa 36.000
  bis 50.000 Dokumente (geschätzt). Danach wird abgelehnt.
- Der Superblock und der BDB-Block müssen in ihren vorhandenen Platz passen.
- Weiterhin gilt: nur ODS 55. Damals gingen nur Text, Textlisten und Zahlen, und die
  Datenbank musste schon einmal ein Dokument enthalten haben (behoben in den
  Abschnitten 24 bis 26).
- Replikation und Volltextindex sind nicht geprüft.

## 24. Schreiben: neue Feldnamen (2026-12-22)

`create_document` trägt unbekannte Feldnamen in die Namenstabelle (BDB) ein.
`add_field` ergänzt ein Feld in einem vorhandenen Dokument.

### 24.1 Hashtabelle der Namen

Für 130 gezielt gewählte Namen, die Notes in sechs Schritten in wachsende Tabellen
eintrug, ließ sich der volle Hashwert aus den Resten nach verschiedenen Tabellengrößen
berechnen. Die daraus abgeleitete Funktion erzeugt alle Tabellen der Testdatenbanken
genau so, wie Notes sie geschrieben hat. Vor jedem Eintrag baut der Writer die vorhandene
Tabelle nach und lehnt ab, wenn sie abweicht.

Der Leser verstand zwei Formen sehr großer Namenstabellen nicht: mehrere Textblöcke
(über 64 KB Namen) und unkomprimierte CX-Segmente. Beides ist ergänzt.

### 24.2 Vergleich mit Notes

`edit_many` legt Dokumente mit zusätzlichen Feldern an und ergänzt Felder in anderen,
mit Umlauten im Namen und wechselndem Werttyp:

| Prüfung | Datei 1 | Datei 2 |
|---|---:|---:|
| neue Feldnamen | 40 | 502 |
| neue Dokumente / ergänzte Felder | 300 / 70 | 500 / 51 |
| Werte gleich in Notes | 1.965/1.965 | 3.154/3.154 |
| alte Ansichtseinträge | 0 | 0 |

Danach schrieb Notes ein Dokument mit allen diesen Namen in Großbuchstaben und 30
eigenen. Es fand jeden vorhandenen Namen wieder: Die Tabelle wuchs um genau 30. Auch nach
`ncompact` waren alle Werte gleich.

`edit_sample` in Kopien von sieben vorhandenen und sechs umgewandelten Datenbanken
(24.4): 333 geänderte und 332 ergänzte Felder, 935 neue Dokumente.

| Prüfung | Ergebnis |
|---|---:|
| andere Items verändert (eigener Leser) | 0 |
| Items gleich zwischen Notes und Leser | 627.287 |
| Items mit anderem Wert | 1 |
| Dokumente über die Universal-ID gefunden | 4.773 von 4.773 |

Der eine andere Wert (Typ `0x0100`) weicht auch in der unbearbeiteten Datei ab.
`nfixup` meldete nichts.

Dabei fielen zwei unnötige Ablehnungen auf, beide behoben: Datenbanken mit Anhängen haben
ein zweites Verzeichnis mit kürzeren Schlüsseln, und in Dokumenten mit Antworten stehen
die Antwort-IDs vor den Non-Summary-Werten. Die Antwortbeziehungen blieben erhalten.

### 24.3 Grenzen

Notes erlaubt 250 Zeichen je Name und nahm in einer Datenbank knapp 65.535 Namen an. Der
Writer lehnt ab:

- Namen, die mit `$` beginnen, leer oder länger als 250 Zeichen sind,
- neue Namen mit anderen Zeichen als denen aus CP850 (westeuropäische Schrift), weil nur
  deren Kleinschreibung mit Notes verglichen ist,
- neue Namen, wenn alle zusammen mehr als 64.918 Byte brauchen,
- neue Felder in Profildokumenten, wenn die Änderungszeit mitgeschrieben wird: Sie stehen
  nicht im Verzeichnis der Universal-IDs.

87 Tests laufen durch. Der Export der 18 Testdatenbanken ist unverändert (8.863 Notes, 0
Unterschiede).

### 24.4 Ältere Datenbanken umwandeln

Der Writer schreibt nur ODS 55. `ncompact -c` der installierten Notes-Version bringt
Kopien älterer Datenbanken ohne weitere Einstellung auf diesen Stand. Geprüft mit fünf
Dateien in ODS 43, einer in ODS 52 und einer in ODS 20, vorher und nachher mit dem
eigenen Leser gelesen:

| Prüfung | Ergebnis |
|---|---:|
| Notes vorher / nachher | 3.494 / 3.491 |
| gleiche Note-ID und Universal-ID | 3.491 |
| gleiche Items | 551.108 |

Die drei fehlenden Einträge hatten kein einziges Feld. Anders sind nur `$Flags`, `$Daos`
und `$LargeSummary`, die Notes beim Umwandeln selbst setzt. Sechs der sieben Ergebnisse
hat der Writer danach bearbeitet (24.2); die siebte enthält keine Dokumente.

## 25. Schreiben: Datumswerte (2026-12-22)

`FieldValue::Time` schreibt ein Datum, eine Uhrzeit oder einen Zeitpunkt,
`FieldValue::TimeList` Listen und Zeiträume. Vorlage waren rund 50 Werte, die Notes selbst
gespeichert hat, darunter Zeitzonen, Grenzen des Kalenders und Zeiträume.

### 25.1 Vergleich mit Notes

`edit_many` erzeugte zwei Datenbanken mit zufälligen Datumswerten neben Texten und Zahlen:
Datum 1753 bis 2954, Zeitpunkte 1980 bis 2101, Abstand zu UTC bis ±12:45 Stunden. Der Vergleich
rechnet die erwarteten Zeitpunkte mit Windows in die Ortszeit um, nicht mit `nsf-core`:

| Prüfung | Datei 1 | Datei 2 |
|---|---:|---:|
| Werte gleich in Notes | 1.971/1.971 | 2.541/2.541 |
| davon Datumsfelder | 191 | 217 |
| alte Ansichtseinträge | 0 | 0 |
| nach Arbeit in Notes, `ncompact` und `nfixup` gleich | 1.971 | 2.541 |

`nfixup` meldete nichts. In einem Dokument mit allen Formen rechnen `@Year`, `@Hour`,
`@Adjust`, `@Date` und Vergleiche richtig, die Suche nach Datum findet es, und eine nach
Datum sortierte Ansicht reiht es zwischen Dokumenten von Notes ein.

`edit_sample` in Kopien von zwölf vorhandenen Datenbanken, jedes dritte ergänzte Feld ein
Datum: 0 andere Items verändert, 87.744 Items gleich zwischen Notes und Leser, 1 anders
(dasselbe wie in 24.2, auch in der unbearbeiteten Datei).

### 25.2 Leser

- Datum ohne Uhrzeit, Uhrzeit ohne Datum und leere Werte gab der Leser bisher als Bytes
  aus, ebenso Zeitpunkte ab 2269. Jetzt stehen sie als ISO 8601 in `show` und `export`.
- `export` gibt auch Datumslisten und Zeiträume aus. In den 18 Testdatenbanken kommen
  dadurch 5.279 Werte dazu; die übrigen 143.861 Felder sind unverändert.
- Der 29. Februar 2000 wurde als 1. März ausgegeben. Ein Test prüft jetzt jeden Tag von
  1753 bis 9999.
- 838 Datumsfelder bleiben im Export `null`: Fast alle bestehen aus Nullbytes.

### 25.3 Grenzen

Der Writer lehnt ab:

- Zeitpunkte ohne Abstand zu UTC oder mit einem, der keine Viertelstunde trifft,
- Jahre vor 1753, weil Notes dort nach dem julianischen Kalender zählt,
- Zeiträume, deren Ende vor dem Anfang liegt (außer bei Uhrzeiten) oder deren Enden
  verschiedene Formen haben,
- leere Einträge in Listen.

Stehen in einer Liste auch Zeiträume, kommen sie wie in Notes hinter die Einzelwerte.
`@Elements` zählt sie dort nicht mit, auch nicht bei Listen, die Notes selbst anlegt.
Ein Datumsfeld lässt sich nicht in eine Liste ändern, weil der Feldtyp bleibt.

91 Tests laufen durch.

## 26. Schreiben: lange Texte, Rich-Text, leere Datenbanken (2026-12-22)

`FieldValue::LongText` legt einen Text außerhalb der Summary-Werte ab,
`FieldValue::RichText` schreibt Text mit Absätzen, Fett, Kursiv, Unterstrichen,
Durchgestrichen und Schriftgröße. Die Ablage richtet sich nach Notes: kurze Werte im
Record, längere in einem Objekt mit eigenen Seiten. `set_field` ändert damit auch Werte,
die schon außerhalb des Records stehen.

### 26.1 Gefundene Regeln

`nfixup` erklärte die ersten Versuche für beschädigt und löschte die Dokumente. Drei
Angaben fehlten; jede ist an vorhandenen Dateien nachgeprüft:

| Regel | Beleg |
|---|---|
| Flag `0x2000` im Note-Header bei Werten im Record | alle 341 solchen Notes |
| Prüfsumme im Objekt, je Wert neu ausgerichtet | 8.884 von 8.884 Objekten |
| Byte 62 des Objekts gleich Byte 84 der Note | 8.702 von 8.702 Objekten |

Zur Gegenprobe setzt der Writer jede Note von 21 Dateien unverändert neu zusammen: 9.610
Records und alle 8.884 Objekte sind bytegleich, abgesehen von ihrem Ort und ungenutzten
Bytes am Ende des Records. Bei 292 Notes liegen mehr als 400 Byte im Record; dafür legt der
Writer ein Objekt an, und Notes nimmt das an.

### 26.2 Vergleich mit Notes

`edit_many` mit zufälligen Texten bis 1.000.000 Zeichen je Rich-Text-Feld, gemischt mit den
bisherigen Feldtypen:

| Datei | Werte gleich in Notes | nach Arbeit in Notes und `ncompact` |
|---|---:|---:|
| 200 neue Dokumente, 600 Änderungen | 1.886/1.886 | 1.886 |
| 600 neue Dokumente, 1.500 Änderungen | 5.342/5.342 | 5.342 |
| 60 neue Dokumente, Rich-Text bis 1.000.000 Zeichen | 583/583 | 583 |
| 700 neue Dokumente, vorher nur eine Ansicht | 4.900/4.900 | 4.900 |
| 60 neue Dokumente, vorher ganz leer | 480/480 | 480 |

- `nfixup` meldet in keiner Datei etwas.
- Im DXL-Export von Notes stehen alle vier Stile und Größen von 10 bis 250 Punkt richtig.
- Notes ergänzte in 200 Dokumenten den Rich-Text und ersetzte den langen Text. `nfixup`
  meldet danach nichts, und der Leser findet alle 200 Ergänzungen.
- Ansichten zeigen keine veralteten Werte.

`edit_sample` in Kopien von 13 vorhandenen Datenbanken, jedes dritte ergänzte Feld ein
langer Text oder Rich-Text: 0 andere Items verändert, 616.725 Items gleich zwischen Notes
und Leser, 1 anders (dasselbe wie in 24.2). `nfixup` meldet nichts.

### 26.3 Leser

Der Leser hielt Notes für nicht vollständig erklärt, wenn hinter Werten im Record Platz für
einen Objekt-Header frei war oder die Note Antworten hatte. Beides zählt jetzt mit; in
einer umgewandelten Datei betraf das 291 Notes, die der Writer deshalb ablehnte. Der
Export der 18 Testdatenbanken ist unverändert (8.863 Notes).

### 26.4 Grenzen

- Ansichten und Suchformeln sehen Werte außerhalb des Records nicht. Texte für Ansichten
  gehören deshalb in `Text`, nicht in `LongText`. Das ist in Notes ebenso.
- Ein langer Text bleibt auf 32 KB begrenzt, ein Rich-Text-Feld auf etwa 7 MB.
- Rich-Text wird als Ganzes ersetzt, samt Bildern und Verweisen auf Anhänge. Die
  Anhänge selbst bleiben in der Note.
- Schreiben lassen sich keine Bilder, Tabellen, Links, Farben und andere Schriftarten.
- Abgelehnt werden signierte, verschlüsselte und komprimierte Werte, außerdem Änderungen
  an Werten in gemeinsamen Non-Summary-Buckets.
- Beim ersten Dokument reserviert Notes zusätzlich einen RRV-Eintrag für Gestaltung. Der
  Writer lässt das weg; Notes legt danach trotzdem fehlerfrei weitere Dokumente an.

97 Tests laufen durch.

## 27. Dokumente löschen (2026-12-22)

`nsf_writer::delete_document` löscht ein Dokument und hinterlässt einen Löschvermerk, damit
die Replikation es auch in anderen Repliken löscht. Es entsteht immer eine neue Datei, und
nur ODS 55 wird angenommen.

### 27.1 Was Notes beim Löschen ändert

Notes löschte in Kopien einer Testdatenbank einzelne Dokumente (einfach, mit Werten im
Record, mit Objekt, mit einem und zwei Anhängen, Eltern und Antworten auf drei Ebenen) und
mehrere nacheinander, zusammen 16 Fälle. Der Aufbau der Vermerke steht in
`docs/format-notes.md`.

Der Writer erzeugt in allen 16 Fällen denselben Zustand: Vermerke, Antwortlisten,
RRV-Einträge, ID-Liste, Log, Verzeichnis der Universal-IDs, freie Seiten und Zähler. Anders
sind die Zeiten, die Kompression des Superblocks, ungenutzte Bytes am Ende von Records und
die Lage im Bucket: Der Writer schließt Lücken, Notes lässt sie.

Dabei fielen drei Fehler auf:

- Der Zähler `0x336` zählt Seiten, nicht Dokumente. Bei Dokumenten ab etwa 384 Byte und bei
  neuen Buckets zählte der Writer bisher zu wenig.
- In einem leeren Log blieb die Angabe des höchsten Eintrags unbesetzt.
- Der **Leser** hielt ein gelöschtes Dokument mit verbliebenen Antworten für ein lebendes
  ohne Felder. Er erkennt es jetzt am Flag. In den 18 Testdatenbanken kam das nicht vor, ihr
  Export ist unverändert (8.863 Notes).

### 27.2 Vergleich mit Notes

`edit_many` löscht zwischen zufälligen Änderungen und neuen Dokumenten:

| Datei | gelöscht | Prüfungen gleich in Notes | nach Arbeit in Notes und `ncompact` |
|---|---:|---:|---:|
| 200 neue Dokumente, 600 Änderungen, mit Antworten und Anhängen | 120 | 1.463/1.463 | 1.463 |
| 500 neue Dokumente, 1.200 Änderungen | 350 | 2.554/2.554 | 2.554 |
| 60 neue Dokumente, vorher ganz leer | 50 | 130/130 | 130 |

- `nfixup` meldet in keiner Datei etwas, Ansichten zeigen keine gelöschten oder
  veralteten Einträge.
- **Replikation:** Notes glich die erste Datei mit einer Kopie des Ausgangszustands ab. Alle
  120 gelöschten Dokumente sind danach auch dort weg, und 844 verglichene Werte der übrigen
  stimmen. Dafür lief Notes mit einem eigenen, leeren Datenverzeichnis.
- Ein Ordner verliert die gelöschten Dokumente, wie nach dem Löschen durch Notes.

`edit_sample` löschte in Kopien von 12 vorhandenen Datenbanken 281 Dokumente mit 32
Anhängen. Notes öffnet keines davon mehr und alle anderen Notes. 69.279 Items sind gleich
zwischen Notes und Leser, 1 anders (dasselbe wie in 24.2). Alle übrigen Anhänge sind
bytegleich, `nfixup` meldet nichts. In einer weiteren Kopie wurden alle 41 Dokumente
gelöscht; Notes legt dort danach neue an.

### 27.3 Grenzen

- Antworten bleiben beim Löschen des Elterndokuments erhalten, wie in Notes.
- Gelöscht werden nur Dokumente aus der Liste der Dokumente, keine Gestaltung und keine
  Profildokumente.
- Abgelehnt werden Dokumente mit Objekten unbekannter Art, mit einem Anhang, den eine
  andere Note mitbenutzt, und mit Werten in gemeinsamen Non-Summary-Buckets. In den
  geprüften ODS-55-Dateien kam das bei keinem Dokument vor.
- Der Inhalt ist danach nicht überall überschrieben. Reste können in unbenutzten Teilen der
  Datei stehen, bis Notes sie kompaktiert.
- Das weiche Löschen (Papierkorb) mancher Datenbanken wird nicht nachgebildet; der Writer
  löscht endgültig.
- Notes entfernt Vermerke, die älter als das Löschintervall der Datenbank sind.

105 Tests liefen durch.

## 28. Anhänge hinzufügen

`nsf_writer::attach_file` hängt eine Datei an ein Dokument an, auf Wunsch mit einem Verweis
im Rich-Text. Gespeichert wird unkomprimiert, was Notes bei schlecht komprimierbaren Dateien
selbst tut.

### 28.1 Vergleich mit Notes

Notes hängte 13 Dateien von 0 bis 300.000 Byte und drei von 7 bis 20 MB in Kopien an. Für die
10 unkomprimierten kleineren erzeugt der Writer **bytegleiche Objekte**. ID-Vergabe, Zähler
und Belegung folgen denselben Regeln; der Aufbau steht in `docs/format-notes.md`.

Notes löst jede Datei mit richtigem Inhalt heraus (SHA-256), auch nach `nfixup` und
`ncompact`: alle Größen einschließlich 0 Byte und 20 MB, 600 Dateien in drei Dokumenten (dabei
wird eine ID-Seite voll), Umlaute und Eurozeichen im Namen, das erste Dokument einer leeren
Datenbank und ein von Notes angelegtes Rich-Text-Feld, das schon zwei Dateien enthielt.

| Datei von `edit_many` | angehängt | Prüfungen gleich in Notes | nach `ncompact` |
|---|---:|---:|---:|
| 60 neue Dokumente, 400 Änderungen, 15 gelöscht | 114 | 838/838 | 838 |
| 150 neue Dokumente, 1.200 Änderungen, 60 gelöscht | 369 | 1.847/1.847 | 1.847 |
| 60 neue Dokumente, vorher ganz leer | 45 | 501/501 | 501 |

- **Weiterarbeiten in Notes:** eine weitere Datei anhängen, eine entfernen und ein Dokument
  mit Dateien löschen geht; `nfixup` meldet danach nichts.
- **Replikation:** Nach dem Abgleich mit einer Kopie des Ausgangszustands sind dort alle
  104 Dateien vorhanden und gleich.

`edit_sample` hängte in Kopien von 12 vorhandenen Datenbanken 593 Dateien an, die Hälfte mit
Verweis. Notes liefert alle 593 richtig, vor und nach `ncompact`. 76.663 Items sind gleich
zwischen Notes und Leser, 1 anders (dasselbe wie in 24.2). `nfixup` meldet nur eine doppelte
Universal-ID, die auch das Original schon hat.

### 28.2 Fehler im Leser: gleich alte Superblöcke

In einer der 12 Datenbanken hielt `nfixup` zunächst fünf Dokumente mit neuen Dateien für
beschädigt und löschte sie. Ursache war die Auswahl des Superblocks. Beide Kopien trugen
dieselbe Zeit, aber die Schreibzähler 41 und 39. Leser und Writer nahmen die ältere, Notes
die andere. Dort fehlte die Belegungskarte für den Teil hinter 16 MB.

Bei gleicher Zeit entscheidet jetzt der Zähler. Gleiche Zeiten sind häufig: In 7 von 25
geprüften Dateien kommen sie vor, in 6 davon war die Wahl nur zufällig richtig. Der Fehler
betraf auch die früheren Schreibfunktionen. Der Export der 18 Testdatenbanken ist
unverändert (8.863 Notes).

### 28.3 Grenzen

- Ein Dokument kann bis zu 256 Dateien enthalten, jede unter 2 GB. Geprüft ist bis 20 MB.
- Zwei Dateien mit gleichem Namen in einem Dokument werden abgelehnt (Groß- und
  Kleinschreibung zählt nicht), ebenso verschlüsselte Dokumente.
- Verweise gehen nur in Rich-Text-Felder, nicht in MIME-Inhalte und signierte Felder. Ohne
  Verweis lassen sich auch dort Dateien anhängen. Ob Notes die Signatur eines solchen
  Dokuments danach noch anerkennt, ist nicht geprüft.
- Der Verweis zeigt den Dateinamen als Text, ohne das Symbol, das Notes einbettet. Geprüft
  ist er über die Notes-Schnittstelle, nicht durch Anklicken im Client.
- Die Dateien werden nicht komprimiert. Notes liest sie, die Datenbank wird nur größer.

112 Tests laufen durch. Robustheit: 2.062 Fälle, 0 Panics.

## 29. Antwortdokumente

`nsf_writer::create_response` legt eine Antwort auf ein Dokument an, das selbst eine Antwort
sein kann. Die Antwort bekommt `$REF`, das Elterndokument einen Eintrag in seiner Liste.

### 29.1 Vergleich mit Notes

Notes und der Writer legten in Kopien derselben Datenbank dieselben Antworten an: drei auf ein
Dokument und eine auf eine Antwort. Der Record des Elterndokuments ist **bytegleich** mit dem
von Notes, bis auf unbenutzte Bytes am Ende, in denen Notes Reste stehen lässt. Bei der Antwort
unterscheiden sich nur Universal-ID, Zeiten und `$UpdatedBy`, das der Writer nicht schreibt.
Abweichend zählt Notes im Dateikopf bei `0x3D4` weiter, sobald eine Datei erneut geöffnet und
beschrieben wird; die Bedeutung ist offen.

In einer Notes-Ansicht ist die Hierarchie beider Dateien gleich, auch bei einer Kette von 34
Antworten (Notes zeigt 31 Ebenen) und in einer Datenbank ohne Antwortlisten.

| Datei von `edit_many` | Antworten | davon gelöscht | Prüfungen gleich in Notes | nach `ncompact` |
|---|---:|---:|---:|---:|
| 150 neue Dokumente, 400 Änderungen, 40 gelöscht | 99 | 1 | 1.672/1.672 | 1.672 |
| 120 neue Dokumente, vorher ganz leer, 20 gelöscht | 83 | 8 | 1.039/1.039 | 1.039 |
| 600 neue Dokumente, 1.500 Änderungen, 150 gelöscht | 404 | 20 | 5.579/5.579 | 5.579 |

Geprüft wird bei jeder Antwort das Elterndokument und bei jedem Dokument die Liste in beide
Richtungen. „Gelöscht“ sind Antworten, die noch in einer Liste stehen, weil sie selbst Antworten
haben. Notes liefert sie als ungültige Dokumente und entfernt sie beim Kompaktieren; das ist in
Dateien, die nur Notes bearbeitet hat, genauso.

- **Weiterarbeiten in Notes:** auf unsere Antworten antworten, sie ändern und löschen geht,
  auch abwechselnd mit dem Writer. `nfixup` meldet danach nichts.
- **Replikation:** Zwei Repliken bekamen verschiedene Antworten auf dasselbe Dokument. Danach
  haben beide alle vier, in derselben Hierarchie.

`edit_sample` legte in Kopien von 12 vorhandenen Datenbanken 396 Antworten an und löschte danach
einen Teil der Elterndokumente. `nfixup` meldet nichts. Keine Antwort fehlt in der Liste eines
vorhandenen Elterndokuments. 70.155 Items sind gleich zwischen Notes und Leser, 1 anders
(dasselbe wie in 24.2). Der Export der 18 Testdatenbanken ist unverändert.

### 29.2 Grenzen

- Ein kleines Dokument kann 15.793 Antworten haben, ein großes weniger. Bis dahin ist es in
  Notes geprüft. Danach legt Notes die Liste anders ab; der Writer lehnt das ab. Solche
  Dokumente kann er auch nicht ändern oder löschen, und auch ihre Antworten nicht löschen.
- Antworten auf Profildokumente, Gestaltung und gelöschte Dokumente werden abgelehnt.
- Ein vorhandenes Dokument nachträglich zur Antwort zu machen ist nicht möglich.
- Felder aus dem Elterndokument übernimmt der Writer nicht. In Notes tut das die Maske.

117 Tests laufen durch. Robustheit: 1.086 Fälle, 0 Panics.
