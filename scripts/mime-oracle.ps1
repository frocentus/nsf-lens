param([Parameter(Mandatory = $true)][string]$DatabasePath,
      [Parameter(Mandatory = $true)][string]$NoteIdFile,
      [Parameter(Mandatory = $true)][string]$OutFile)

# Lets Notes walk and decode the MIME entities of the listed notes (hex note
# IDs) and writes "note ID, item, content type, size, SHA-256" per entity; size
# and hash are "-" for containers. Use on copies only.
$ErrorActionPreference = 'Stop'
$depthFirst = 1723
$session = New-Object -Com 'Lotus.NotesSession'
$session.Initialize()
$session.ConvertMime = $false
$db = $session.GetDatabase('', (Resolve-Path -LiteralPath $DatabasePath).Path)
if ($null -eq $db -or -not $db.IsOpen) { throw "Notes could not open $DatabasePath" }
$tmp = Join-Path ([IO.Path]::GetTempPath()) ('nsf-lens-' + [guid]::NewGuid().ToString('N'))
$sha = [Security.Cryptography.SHA256]::Create()
$ids = @(Get-Content -LiteralPath $NoteIdFile | Where-Object { $_ })
$rows = foreach ($id in $ids) {
    try { $doc = $db.GetDocumentByID($id) } catch { $doc = $null }
    if ($null -eq $doc) { continue }
    $names = @($doc.Items | Where-Object { $_.Type -eq 25 } | ForEach-Object { [string]$_.Name } | Select-Object -Unique)
    foreach ($name in $names) {
        $entity = $doc.GetMIMEEntity($name)
        while ($null -ne $entity) {
            $type = "$($entity.ContentType)/$($entity.ContentSubType)".ToLowerInvariant()
            if ($type -match '^(multipart/|message/rfc822)') { "$id`t$name`t$type`t-`t-" }
            else {
                $entity.DecodeContent()
                $stream = $session.CreateStream()
                if (-not $stream.Open($tmp, 'binary')) { throw 'stream' }
                $stream.Truncate()
                $entity.GetContentAsBytes($stream, $true)
                $stream.Close()
                # Notes leaves no file behind for an empty part.
                $bytes = if (Test-Path -LiteralPath $tmp) { [IO.File]::ReadAllBytes($tmp) } else { [byte[]]@() }
                if ($null -eq $bytes) { $bytes = [byte[]]@() }
                $hash = [BitConverter]::ToString($sha.ComputeHash($bytes)).Replace('-', '').ToLowerInvariant()
                "$id`t$name`t$type`t$($bytes.Length)`t$hash"
            }
            $entity = $entity.GetNextEntity($depthFirst)
        }
    }
}
Remove-Item -LiteralPath $tmp -ErrorAction SilentlyContinue
$full = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutFile)
[IO.File]::WriteAllLines($full, [string[]]@($rows), (New-Object Text.UTF8Encoding $false))
"$(@($rows).Count) entities in $($ids.Count) notes"
