param(
    [Parameter(Mandatory = $true)][string]$SourceExport,
    [Parameter(Mandatory = $true)][string]$TargetOracle,
    [Parameter(Mandatory = $true)][string]$ImportReport,
    [string]$ReportJson,
    [int]$MaxExamples = 30
)

# Verifies the W0 Notes-API roundtrip independently of the raw parser:
# - expected values come from the source export (what the importer was given);
# - actual values come from a fresh Notes COM oracle on the target database;
# - documents are matched through the source->target NoteID map written by the
#   importer (new documents get new NoteIDs in general).
$ErrorActionPreference = 'Stop'
$export = Get-Content -LiteralPath $SourceExport -Raw | ConvertFrom-Json
$oracle = Get-Content -LiteralPath $TargetOracle -Raw | ConvertFrom-Json
$import = Get-Content -LiteralPath $ImportReport -Raw | ConvertFrom-Json

$mapBySource = @{}
foreach ($m in @($import.document_map)) {
    $mapBySource[[int64][Convert]::ToUInt32([string]$m.source_note_id_hex, 16)] = $m
}
$targetDocs = @{}
foreach ($d in @($oracle.documents)) {
    $targetDocs[[int64][Convert]::ToUInt32([string]$d.note_id, 16)] = $d
}

$stats = [ordered]@{
    source_documents       = @($export.documents).Count
    target_oracle_documents = @($oracle.documents).Count
    mapped_documents       = 0
    missing_target_docs    = 0
    missing_mapping        = 0
    expected_fields        = 0
    matched_fields         = 0
    mismatched_fields      = 0
    missing_fields         = 0
    matched_by_kind        = [ordered]@{}
    mismatched_by_kind     = [ordered]@{}
    examples               = @()
}

function Add-W0Example {
    param([string]$Kind, [string]$SourceNote, [string]$Field, [string]$Expected, [string]$Actual)
    if ($stats.examples.Count -ge $MaxExamples) { return }
    $stats.examples += [pscustomobject]@{
        kind = $Kind; source_note = $SourceNote; field = $Field; expected = $Expected; actual = $Actual
    }
}

function Norm-Text([AllowNull()][object]$Value) {
    if ($null -eq $Value) { return $null }
    if ($Value -is [System.Array]) {
        $Value = ((@($Value) | ForEach-Object { [string]$_ }) -join ';')
    }
    return ([string]$Value -replace "`r`n", "`n" -replace "`r", "`n")
}

foreach ($sd in @($export.documents)) {
    $sid = [int64]$sd.note_id
    if (-not $mapBySource.ContainsKey($sid)) {
        $stats.missing_mapping++
        Add-W0Example 'missing_mapping' ([string]$sd.note_id_hex) '' '' ''
        continue
    }
    $tid = [int64][Convert]::ToUInt32([string]$mapBySource[$sid].target_note_id_hex, 16)
    if (-not $targetDocs.ContainsKey($tid)) {
        $stats.missing_target_docs++
        Add-W0Example 'missing_target_doc' ([string]$sd.note_id_hex) '' '' ''
        continue
    }
    $stats.mapped_documents++
    $td = $targetDocs[$tid]
    $targetGroups = @{}
    foreach ($g in (@($td.items) | Group-Object -Property name)) { $targetGroups[[string]$g.Name] = @($g.Group) }

    $seen = New-Object 'System.Collections.Generic.HashSet[string]' ([System.StringComparer]::OrdinalIgnoreCase)
    foreach ($f in @($sd.fields)) {
        $name = [string]$f.name
        $kind = [string]$f.effective_kind
        if ([string]::IsNullOrEmpty($name)) { continue }
        if ($name.StartsWith('$')) { continue }
        if ($kind -notin @('text', 'text_list', 'number')) { continue }
        if ($null -eq $f.value) { continue }
        if (-not $seen.Add($name)) { continue }

        $stats.expected_fields++
        if (-not $stats.matched_by_kind.Contains($kind)) { $stats.matched_by_kind[$kind] = 0 }
        if (-not $stats.mismatched_by_kind.Contains($kind)) { $stats.mismatched_by_kind[$kind] = 0 }

        if (-not $targetGroups.ContainsKey($name)) {
            $stats.missing_fields++
            $stats.mismatched_by_kind[$kind]++
            Add-W0Example 'missing_field' ([string]$sd.note_id_hex) $name (Norm-Text $f.value) '<missing>'
            continue
        }

        $matched = $false
        $actualText = ''
        foreach ($ti in $targetGroups[$name]) {
            $actualText = [string]$ti.text
            if ($kind -eq 'number') {
                $a = 0.0; $b = 0.0
                $pa = [double]::TryParse(([string]$ti.text), [Globalization.NumberStyles]::Float,
                    [Globalization.CultureInfo]::InvariantCulture, [ref]$a)
                if (-not $pa) {
                    # Notes renders some numbers with the client locale (for
                    # example a decimal comma in de-DE).
                    $pa = [double]::TryParse(([string]$ti.text), [Globalization.NumberStyles]::Float,
                        [Globalization.CultureInfo]::CurrentCulture, [ref]$a)
                }
                $pb = [double]::TryParse(([string]$f.value), [Globalization.NumberStyles]::Float,
                    [Globalization.CultureInfo]::InvariantCulture, [ref]$b)
                if ($pa -and $pb -and [Math]::Abs($a - $b) -le 1e-9 * [Math]::Max(1.0, [Math]::Abs($b))) {
                    $matched = $true; break
                }
            }
            elseif ((Norm-Text $f.value) -ceq (Norm-Text $ti.text)) {
                $matched = $true; break
            }
        }
        if ($matched) {
            $stats.matched_fields++
            $stats.matched_by_kind[$kind]++
        }
        else {
            $stats.mismatched_fields++
            $stats.mismatched_by_kind[$kind]++
            Add-W0Example 'field_mismatch' ([string]$sd.note_id_hex) $name (Norm-Text $f.value) (Norm-Text $actualText)
        }
    }
}

if ($ReportJson) {
    $stats | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $ReportJson -Encoding utf8
}
"source_docs=$($stats.source_documents) target_oracle_docs=$($stats.target_oracle_documents) mapped=$($stats.mapped_documents) missing_target_docs=$($stats.missing_target_docs) missing_mapping=$($stats.missing_mapping)"
"fields expected=$($stats.expected_fields) matched=$($stats.matched_fields) mismatched=$($stats.mismatched_fields) missing=$($stats.missing_fields)"
"matched_by_kind: " + (($stats.matched_by_kind.GetEnumerator() | Sort-Object Name | ForEach-Object { "$($_.Name)=$($_.Value)" }) -join ', ')
if ($stats.examples.Count) { $stats.examples | Select-Object -First $MaxExamples | Format-Table -Wrap -AutoSize }
