param([Parameter(Mandatory = $true)][string]$OutputPath,
      [Parameter(Mandatory = $true)][string]$TruthPath)

# Creates a database with rich text of known content and writes the expected
# text and pictures (size, SHA-256) per document. Synthetic data only.
$ErrorActionPreference = 'Stop'
$full = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputPath)
if (Test-Path -LiteralPath $full) { throw "$full already exists" }
$session = New-Object -Com 'Lotus.NotesSession'
$session.Initialize()
$db = $session.GetDbDirectory('').CreateDatabase($full, $true)
$db.Title = 'Synthetic rich text'
$truth = New-Object Collections.ArrayList
$umlauts = "Pr$([char]0xFC)fung $([char]0xDC)bergr$([char]0xF6)$([char]0xDF)e $([char]0x20AC) $([char]0x2013) $([char]0x0142)$([char]0x03A9)$([char]0x0416)"

function Add-Doc([string]$Case, [scriptblock]$Fill, [string]$Text) {
    $doc = $db.CreateDocument()
    [void]$doc.ReplaceItemValue('Form', 'Synthetic')
    [void]$doc.ReplaceItemValue('Case', $Case)
    $body = $doc.CreateRichTextItem('Body')
    & $Fill $body
    $body.Update()
    if (-not $doc.Save($true, $false)) { throw "save $Case" }
    [void]$truth.Add([pscustomobject]@{ case = $Case; note_id = $doc.NoteID; text = $Text; pictures = @() })
}

Add-Doc 'plain' { param($b) $b.AppendText('Eine Zeile') } 'Eine Zeile'
Add-Doc 'umlauts' { param($b) $b.AppendText($umlauts) } $umlauts
Add-Doc 'runs' {
    param($b)
    $style = $session.CreateRichTextStyle()
    $b.AppendText('normal ')
    $style.Bold = 1; $b.AppendStyle($style); $b.AppendText('fett')
    $style.Bold = 0; $style.FontSize = 18; $b.AppendStyle($style); $b.AppendText(' gross')
    $b.AddNewLine(1); $b.AppendText('neue Zeile')
    $b.AddNewLine(1, $true); $b.AppendText('neuer Absatz')
    $b.AddTab(1); $b.AppendText('nach Tabulator')
} "normal fett gross`nneue Zeile`nneuer Absatz`tnach Tabulator"
Add-Doc 'table' {
    param($b)
    $b.AppendText('vorher')
    $b.AppendTable(2, 3)
    $nav = $b.CreateNavigator()
    [void]$nav.FindFirstElement(7)
    foreach ($t in 'a', 'b', 'c', 'd', 'e', 'f') {
        $b.BeginInsert($nav); $b.AppendText($t); $b.EndInsert()
        [void]$nav.FindNextElement(7)
    }
} "vorher`na`tb`tc`nd`te`tf"
$long = (1..4000 | ForEach-Object { "Absatz $_ $umlauts" })
Add-Doc 'long' { param($b) foreach ($l in $long) { $b.AppendText($l); $b.AddNewLine(1, $true) } } ($long -join "`n")
Add-Doc 'empty' { param($b) } ''

# Pictures: only the DXL importer accepts them.
Add-Type -AssemblyName System.Drawing
$sha = [Security.Cryptography.SHA256]::Create()
foreach ($spec in @(@('gif', 20), @('jpeg', 400), @('png', 400), @('png', 30))) {
    $bitmap = New-Object Drawing.Bitmap $spec[1], $spec[1]
    $random = New-Object Random 7
    for ($x = 0; $x -lt $spec[1]; $x++) { for ($y = 0; $y -lt $spec[1]; $y++) {
        $bitmap.SetPixel($x, $y, [Drawing.Color]::FromArgb($random.Next(256), $random.Next(256), $random.Next(256))) } }
    $stream = New-Object IO.MemoryStream
    $bitmap.Save($stream, [Drawing.Imaging.ImageFormat]::($spec[0]))
    $bytes = $stream.ToArray()
    $case = "picture-$($spec[0])-$($spec[1])"
    $dxl = "<?xml version='1.0' encoding='utf-8'?><document xmlns='http://www.lotus.com/dxl' version='9.0' form='Synthetic'>" +
        "<item name='Case'><text>$case</text></item><item name='Body'><richtext><pardef id='1'/><par def='1'>davor " +
        "<picture width='$($spec[1])px' height='$($spec[1])px'><$($spec[0])>$([Convert]::ToBase64String($bytes))</$($spec[0])></picture> danach</par></richtext></item></document>"
    $importer = $session.CreateDxlImporter()
    $importer.DocumentImportOption = 2
    $source = $session.CreateStream()
    [void]$source.WriteText($dxl)
    $importer.Import($source, $db)
    [void]$truth.Add([pscustomobject]@{ case = $case; note_id = $importer.GetFirstImportedNoteID(); text = 'davor  danach'
        pictures = @([pscustomobject]@{ size = $bytes.Length; sha256 = [BitConverter]::ToString($sha.ComputeHash($bytes)).Replace('-', '').ToLowerInvariant() }) })
}
$out = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($TruthPath)
[IO.File]::WriteAllText($out, (ConvertTo-Json @($truth) -Depth 5), (New-Object Text.UTF8Encoding $false))
"$($truth.Count) documents"
