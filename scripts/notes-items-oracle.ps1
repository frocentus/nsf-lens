param([Parameter(Mandatory = $true)][string]$DatabasePath,
      [Parameter(Mandatory = $true)][string]$NoteIdFile,
      [Parameter(Mandatory = $true)][string]$OutFile)

# Read-only COM oracle for *all* note classes: writes one line per note ID with
# the stored item names in order. Values are not written. Use on copies only.
$ErrorActionPreference = 'Stop'
$session = New-Object -Com 'Lotus.NotesSession'
$session.Initialize()
$session.ConvertMime = $false
$db = $session.GetDatabase('', (Resolve-Path -LiteralPath $DatabasePath).Path)
if ($null -eq $db -or -not $db.IsOpen) { throw "Notes could not open $DatabasePath" }
$lines = foreach ($id in (Get-Content -LiteralPath $NoteIdFile)) {
    try {
        $doc = $db.GetDocumentByID($id)
        if ($null -eq $doc) { "$id`tERR`tnull"; continue }
        $names = @(foreach ($i in $doc.Items) { [string]$i.Name })
        "$id`t$($names.Count)`t$($names -join [char]0x1F)"
    }
    catch { "$id`tERR`t$($_.Exception.Message -replace '\s+', ' ')" }
}
$full = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutFile)
[IO.File]::WriteAllLines($full, [string[]]$lines, (New-Object Text.UTF8Encoding $false))
