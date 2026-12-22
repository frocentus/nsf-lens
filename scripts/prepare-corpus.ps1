param(
    [Parameter(Mandatory = $true)][string]$DataDir,
    [Parameter(Mandatory = $true)][string]$ListFile,
    [string]$CorpusDir = (Join-Path $PSScriptRoot '..\corpus\fixtures')
)
# Copies into the workspace only. The data directory is only read.
# ListFile holds one relative NSF/NTF file name per line, which keeps local
# database names out of the source code.
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force -Path $CorpusDir | Out-Null

$names = @(Get-Content -LiteralPath $ListFile | ForEach-Object { $_.Trim() } | Where-Object { $_ })
if ($names.Count -eq 0) { throw "ListFile contains no file names: $ListFile" }

$manifest = foreach ($name in $names) {
    $source = Join-Path $DataDir $name
    if (-not (Test-Path -LiteralPath $source -PathType Leaf)) {
        throw "Source is missing: $source"
    }
    $leaf = Split-Path -Leaf $name
    $destination = Join-Path $CorpusDir $leaf
    if (-not (Test-Path -LiteralPath $destination -PathType Leaf)) {
        Copy-Item -LiteralPath $source -Destination $destination
    }
    $sourceHash = (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash
    $destHash = (Get-FileHash -LiteralPath $destination -Algorithm SHA256).Hash
    if ($sourceHash -ne $destHash) { throw "Hash mismatch for $name" }
    [pscustomobject]@{
        Name = $leaf
        Bytes = (Get-Item -LiteralPath $destination).Length
        Sha256 = $destHash
        SourceUnchanged = $true
    }
}
$manifestPath = Join-Path $CorpusDir '..\fixture-manifest.csv'
$manifest | Export-Csv -LiteralPath $manifestPath -Encoding utf8
$manifest | Format-Table Name,Bytes,SourceUnchanged -AutoSize
"Total: $([math]::Round((($manifest | Measure-Object Bytes -Sum).Sum / 1MB), 1)) MiB in $($manifest.Count) copies"
"Manifest: $manifestPath"
