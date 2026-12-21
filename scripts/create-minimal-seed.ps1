param([Parameter(Mandatory = $true)][string]$TargetNsf)

# Creates a small Notes-owned seed for the W1/W2 writer experiments. This is
# deliberately a Notes COM operation, not an NSF writer: the seed contains one
# document with text, number and text-list items. The writer examples then
# decode/re-encode and modify the seed via raw bytes on a copy.
$ErrorActionPreference = 'Stop'
$targetPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($TargetNsf)
if (Test-Path -LiteralPath $targetPath) { throw "refusing to overwrite $targetPath" }

$session = New-Object -Com 'Lotus.NotesSession'
$session.Initialize()
$directory = $session.GetDbDirectory('')
$db = $directory.CreateDatabase($targetPath, $true)
if ($null -eq $db -or -not $db.IsOpen) { throw 'CreateDatabase failed' }
$doc = $db.CreateDocument()
$values = @(
    @('TextA', 'Aktiv'),
    @('TextB', 'AuditExample'),
    @('TextC', 'SYNTH1'),
    @('TextD', '2030-01-02 03:04'),
    @('TextE', 'Synthetic'),
    @('TextF', 'Sachbearbeiter'),
    @('TextG', 'Hier ist ein langerer deutscher Text mit Umlauten und Zeichen.')
)
foreach ($pair in $values) {
    [void]$doc.ReplaceItemValue([string]$pair[0], [string]$pair[1])
}
[void]$doc.ReplaceItemValue('NumberA', [double]2.0)
[void]$doc.ReplaceItemValue('NumberB', [double]85.0)
[void]$doc.ReplaceItemValue('NumberC', [double]1234.5)
[void]$doc.ReplaceItemValue('TextListA', [string[]]@('eins', 'zwei', 'drei'))
$ok = $doc.Save($true, $false, $false)
$delta = $db.Compact()
"seed=$targetPath save=$ok noteID=$($doc.NoteID) docs=$($db.AllDocuments.Count) size=$($db.Size) compact=$delta"
