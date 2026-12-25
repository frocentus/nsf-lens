param([Parameter(Mandatory = $true)][string]$Source,
      [Parameter(Mandatory = $true)][string]$Output,
      [switch]$All,
      [switch]$Yes)

# Signs design elements with the Notes ID of the user, in a copy of a database:
# images, style sheets, themes, other files, XPages, custom controls and Java
# files that have no signature. With -All those with a signature get a new one.
#
# Notes itself signs, with the ID that it uses at the moment. If the ID has a
# password, Notes asks for it in its own window; this script neither asks for
# the password nor accepts it. Before it signs, it lists the elements and asks;
# -Yes skips the question. The source is only read.
$ErrorActionPreference = 'Stop'
$Source = (Resolve-Path -LiteralPath $Source).Path
$Output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Output)
if (Test-Path -LiteralPath $Output) { throw "$Output already exists" }

function Get-Text($Document, [string]$Name) { [string]@($Document.GetItemValue($Name))[0] }

$session = New-Object -Com 'Lotus.NotesSession'
$session.Initialize()
$user = [string]$session.UserName
if (-not $user) { throw 'Notes has no user ID' }

[IO.File]::Copy($Source, $Output)
$done = $false
$db = $null
try {
    # A copy of a file that is read-only would be read-only as well.
    [IO.File]::SetAttributes($Output, 'Normal')
    $db = $session.GetDatabase('', $Output)
    if (-not $db.IsOpen) { [void]$db.Open() }
    if (-not $db.IsOpen) { throw "Notes could not open $Output" }

    $notes = $db.CreateNoteCollection($false)
    $notes.SelectAllDesignElements($true)
    $notes.BuildCollection()
    $elements = @()
    $others = 0
    $id = $notes.GetFirstNoteID()
    for ($n = 0; $n -lt $notes.Count; $n++) {
        $doc = $db.GetDocumentByID($id)
        $id = $notes.GetNextNoteID($id)
        # The flags g, i and = are for files, images and style sheets.
        $isFile = (Get-Text $doc '$Flags') -cmatch '[gi=]' -and
            ($doc.HasItem('$FileData') -or $doc.HasItem('$ImageData'))
        if ($doc.IsSigned -and -not $All) { continue }
        if ($isFile) {
            $title = (Get-Text $doc '$TITLE').Split('|')[0]
            $elements += [pscustomobject]@{ Id = $doc.NoteID; Title = $title; Signer = [string]$doc.Signer }
        }
        elseif (-not $doc.IsSigned -and $doc.HasItem('$TITLE')) { $others++ }
    }
    if ($others) { "$others other element(s) without a signature stay as they are; sign them in Designer" }
    if (-not $elements) { 'there is nothing to sign'; return }

    foreach ($e in $elements) {
        $before = if ($e.Signer) { " (signed by $($e.Signer))" } else { '' }
        "$($e.Id) $($e.Title)$before"
    }
    "A signature lets this code run with the rights of $user."
    if (-not $Yes) {
        $answer = Read-Host "Sign these $($elements.Count) element(s) as $user? (y/n)"
        if ($answer -ne 'y') { 'nothing was signed'; return }
    }

    foreach ($e in $elements) {
        $doc = $db.GetDocumentByID($e.Id)
        $doc.Sign()
        if (-not $doc.Save($true, $false)) { throw "Notes could not save $($e.Title)" }
    }
    foreach ($e in $elements) {
        # Notes only tells the certifier if the signature is valid.
        $doc = $db.GetDocumentByID($e.Id)
        if (-not $doc.IsSigned -or $doc.Signer -ne $user -or -not $doc.Verifier) {
            throw "the signature of $($e.Title) is not valid"
        }
    }
    $done = $true
    "$($elements.Count) element(s) signed: $Output"
}
finally {
    $doc = $null; $notes = $null; $db = $null; $session = $null
    [GC]::Collect(); [GC]::WaitForPendingFinalizers()
    if (-not $done) { Remove-Item -LiteralPath $Output }
}
