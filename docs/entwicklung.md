# Entwicklung

## Aufbau

```text
crates/nsf-core/    Bibliothek zum Lesen
crates/nsf-cli/     Kommandozeilenprogramm nsf-lens
crates/nsf-writer/  Bibliothek zum Schreiben (experimentell)
scripts/            Testdaten erzeugen, Vergleiche mit Notes
docs/               Dokumentation
PLAN.md             Projektplan und Annahmen
```

`nsf-core` bekommt den Dateiinhalt als `&[u8]` und schreibt nie in eine Datei. Alle Längen und
Adressen werden vor der Benutzung geprüft; beschädigte Dateien führen zu einem `Error`, nicht zu
einem Absturz. `nsf-writer` gibt den Inhalt einer neuen Datei zurück und verändert die Quelle nicht.

Unter `crates/*/examples` liegen neben den Programmen aus der [Anleitung](anleitung.md) kleine
Hilfsprogramme für Diagnose und Tests. Ihr Zweck steht jeweils in den ersten Zeilen.

## Bauen und testen

Nötig ist Rust ab Version 1.75.

```powershell
cargo test
```

```powershell
cargo clippy --all-targets -- -D warnings
```

```powershell
cargo fmt --check
```

Unter Windows braucht die übliche MSVC-Toolchain den Linker aus den Visual Studio Build Tools. Ohne
ihn geht auch die GNU-Toolchain, mit der das Projekt entwickelt wurde:

```powershell
cargo +stable-x86_64-pc-windows-gnu test
```

Der Robustheitstest liest abgeschnittene und veränderte Kopien aller Dateien eines Ordners:

```powershell
cargo run --release -p nsf-core --example robustness_smoke -- corpus/fixtures
```

## Testdaten

Echte Datenbanken gehören nicht ins Repository. `corpus/`, `out/` und `references/` stehen in
`.gitignore`. Die Dokumentation enthält nur Zähler und technische IDs, keine Namen, Texte oder
Anhänge; zwei private Datenbanken heißen darin App-A und App-B.

`scripts/prepare-corpus.ps1` kopiert Datenbanken in den Projektordner. Die `create-*-seed.ps1`
lassen Notes Datenbanken mit bekanntem, erfundenem Inhalt anlegen.

## Mit Notes vergleichen

Maßstab ist, was ein installiertes Notes in derselben Datei liest. Die Skripte `*-oracle.ps1` fragen
es über COM oder die C-Schnittstelle ab, `compare-oracle.ps1` und `check-edits.ps1` vergleichen.
Der COM-Zugriff in Windows PowerShell sieht so aus:

```powershell
$session = New-Object -Com 'Lotus.NotesSession'
$session.Initialize()
$db = $session.GetDatabase('', 'C:\Pfad\zur\kopie.nsf')
$db.AllDocuments.Count
```

- **Nur Kopien öffnen.** Notes schreibt schon beim Öffnen in die Datei.
- Die ProgID muss `Lotus.NotesSession` heißen. `Notes.NotesSession` lieferte im Test ein Objekt ohne
  brauchbare Methoden.
- Notes hält Änderungen im Speicher. Eine Datei erst weiterverwenden, wenn der Notes-Prozess
  beendet ist.
- Notes-Programme nacheinander starten, nicht gleichzeitig.
- `nfixup.exe` und `ncompact.exe` brauchen vollständige Pfade. Relative suchen sie im
  Datenverzeichnis von Notes.

Nach Änderungen am Writer gehören dazu: `nfixup -F -V` auf einer Kopie des Ergebnisses, der Vergleich
mit `check-edits.ps1` und beides noch einmal nach `ncompact -c`.

## Weitere Dokumente

- [format-notes.md](format-notes.md): Aufbau von NSF-Dateien
- [validation.md](validation.md): Messprotokoll mit allen Versuchen, Zahlen und gefundenen Fehlern
- [writer-roadmap.md](writer-roadmap.md): Entscheidungen und offene Punkte beim Schreiben
- [PLAN.md](../PLAN.md): ursprünglicher Plan und was aus den Annahmen wurde
