param([Parameter(Mandatory = $true)][string]$DatabasePath,
      [Parameter(Mandatory = $true)][string]$NoteIdFile,
      [Parameter(Mandatory = $true)][string]$OutFile)

# Lets Notes export the listed notes (hex note IDs) as DXL and writes "note ID,
# format, size, SHA-256" for every picture in it. Use on copies only.
$ErrorActionPreference = 'Stop'
$session = New-Object -Com 'Lotus.NotesSession'
$session.Initialize()
$session.ConvertMime = $false
$db = $session.GetDatabase('', (Resolve-Path -LiteralPath $DatabasePath).Path)
if ($null -eq $db -or -not $db.IsOpen) { throw "Notes could not open $DatabasePath" }
$exporter = $session.CreateDxlExporter()
$exporter.ExitOnFirstFatalError = $false
$sha = [Security.Cryptography.SHA256]::Create()
$pattern = [regex]'<(gif|jpeg|png|bmp|cgm)(?:\s[^>]*)?>([A-Za-z0-9+/=\s]*)</\1>'
$ids = @(Get-Content -LiteralPath $NoteIdFile | Where-Object { $_ })
$rows = foreach ($id in $ids) {
    try { $dxl = [string]$exporter.Export($db.GetDocumentByID($id)) }
    catch { "$id`tERR`t`t$($_.Exception.Message -replace '\s+', ' ')"; continue }
    foreach ($m in $pattern.Matches($dxl)) {
        $bytes = [Convert]::FromBase64String($m.Groups[2].Value)
        $hash = [BitConverter]::ToString($sha.ComputeHash($bytes)).Replace('-', '').ToLowerInvariant()
        "$id`t$($m.Groups[1].Value)`t$($bytes.Length)`t$hash"
    }
}
$full = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutFile)
[IO.File]::WriteAllLines($full, [string[]]@($rows), (New-Object Text.UTF8Encoding $false))
"$(@($rows).Count) pictures in $($ids.Count) notes"
