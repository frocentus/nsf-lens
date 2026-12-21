param(
    [Parameter(Mandatory = $true)][string]$DataDir,
    [string]$OutFile = (Join-Path $PSScriptRoot '..\corpus\inventory.csv')
)

$ErrorActionPreference = 'Stop'
$files = Get-ChildItem -LiteralPath $DataDir -Recurse -File -Include *.nsf,*.ntf |
    Sort-Object FullName

function Read-Le32([byte[]]$Bytes, [int]$Offset) {
    return [BitConverter]::ToUInt32($Bytes, $Offset)
}
function Read-Le16([byte[]]$Bytes, [int]$Offset) {
    return [BitConverter]::ToUInt16($Bytes, $Offset)
}

$rows = foreach ($file in $files) {
    $header = [byte[]]::new(1024)
    $stream = [System.IO.File]::Open($file.FullName, 'Open', 'Read', 'ReadWrite')
    try {
        $read = $stream.Read($header, 0, $header.Length)
    }
    finally {
        $stream.Dispose()
    }
    $sig = if ($read -ge 2) { '{0:X2}{1:X2}' -f $header[0], $header[1] } else { '' }
    $dbSize = if ($read -ge 6) { Read-Le32 $header 2 } else { 0 }
    $ods = if ($read -ge 10) { Read-Le32 $header 6 } else { 0 }
    # DBINFO begins at file offset 6; these offsets are relative to DBINFO.
    $ndPos = if ($read -ge 30) { Read-Le32 $header 20 } else { 0 }
    $dataPos = if ($read -ge 66) { Read-Le32 $header 62 } else { 0 }
    $bdbPos = if ($read -ge 54) { Read-Le32 $header 50 } else { 0 }
    $fileSizePages = if ($read -ge 92) { Read-Le32 $header 88 } else { 0 }
    [pscustomobject]@{
        FullName      = $file.FullName
        Extension     = $file.Extension
        Bytes         = $file.Length
        SignatureHex  = $sig
        DbHeaderSize  = $dbSize
        Ods           = $ods
        NonDataRrvPos = $ndPos
        DataRrvPos    = $dataPos
        BdbPos        = $bdbPos
        FileSizePages = $fileSizePages
        Sha256        = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash
    }
}

$parent = Split-Path -Parent $OutFile
if ($parent) { New-Item -ItemType Directory -Force -Path $parent | Out-Null }
$rows | Export-Csv -LiteralPath $OutFile -NoTypeInformation -Encoding utf8
$rows | Group-Object Ods | Sort-Object Name |
    ForEach-Object { '{0,4} Dateien: ODS {1}' -f $_.Count, $_.Name }
'--- nach Endung ---'
$rows | Group-Object Extension | ForEach-Object { '{0,4} Dateien: {1}' -f $_.Count, $_.Name }
'--- Zeilen ---'
$rows | Group-Object SignatureHex,DbHeaderSize | ForEach-Object { '{0,4} Dateien: {1}' -f $_.Count, $_.Name }
"CSV: $OutFile"
