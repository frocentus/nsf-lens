param(
    [Parameter(Mandatory = $true)][string]$ExportJson,
    [Parameter(Mandatory = $true)][string]$OracleJson,
    [string]$ReportJson,
    [int]$MaxExamples = 30
)

# Compares an `nsf-lens export` JSON with the all-items Notes COM oracle from
# scripts/notes-oracle.ps1 -AllItems. It is intentionally explicit about what
# can be compared semantically: text, text-list and number values are compared;
# binary/rich-text/time values are counted as skipped by Notes item type.
$ErrorActionPreference = 'Stop'
$export = Get-Content -LiteralPath $ExportJson -Raw -Encoding UTF8 | ConvertFrom-Json
$oracle = Get-Content -LiteralPath $OracleJson -Raw -Encoding UTF8 | ConvertFrom-Json

$exDocs = @{}
foreach ($d in @($export.documents)) { $exDocs[[int64]$d.note_id] = $d }
$orDocs = @{}
foreach ($d in @($oracle.documents)) {
    $orDocs[[int64][Convert]::ToUInt32([string]$d.note_id, 16)] = $d
}

$stats = [ordered]@{
    export_file            = $export.source_file
    export_documents       = $exDocs.Count
    oracle_documents       = $orDocs.Count
    missing_documents      = 0
    unid_exact             = 0
    unid_mismatch          = 0
    values_matched         = 0
    values_mismatched      = 0
    fields_missing         = 0
    business_matched       = 0
    business_mismatched    = 0
    business_missing       = 0
    system_matched         = 0
    system_mismatched      = 0
    system_missing         = 0
    non_ascii_matches      = 0
    times_matched          = 0
    times_mismatched       = 0
    skipped_by_type        = [ordered]@{}
    extra_export_fields    = 0
    export_fields_compared = 0
    export_fields_not_checked = 0
    examples               = @()
}

function Add-Example {
    param([string]$Kind, [uint32]$NoteId, [string]$Field, [string]$OracleValue, [string]$ExportValue)
    if ($stats.examples.Count -ge $MaxExamples) { return }
    $stats.examples += [pscustomobject]@{
        kind         = $Kind
        note_id_hex  = ('{0:X8}' -f $NoteId)
        field        = $Field
        oracle_value = $OracleValue
        export_value = $ExportValue
    }
}

function Short-Text {
    param([AllowNull()][object]$Value, [int]$Max = 160)
    if ($null -eq $Value) { return '<null>' }
    $s = [string]$Value
    $s = $s -replace "`r`n", "`n" -replace "`r", "`n"
    if ($s.Length -gt $Max) { $s = $s.Substring(0, $Max) + '…' }
    return $s
}

function Normalize-Text {
    param([string]$Value)
    return ($Value -replace "`r`n", "`n" -replace "`r", "`n")
}

function Export-Text {
    param([AllowNull()][object]$Value)
    if ($null -eq $Value) { return $null }
    if ($Value -is [System.Array]) {
        return ((@($Value) | ForEach-Object { [string]$_ }) -join ';')
    }
    return [string]$Value
}

function Is-SystemField([string]$Name) { return $Name.StartsWith('$') }

foreach ($noteId in ($orDocs.Keys | Sort-Object)) {
    $odoc = $orDocs[[int64]$noteId]
    if (-not $exDocs.ContainsKey([int64]$noteId)) {
        $stats.missing_documents++
        Add-Example 'missing_document' ([uint32]$noteId) '' '' ''
        continue
    }
    $edoc = $exDocs[[int64]$noteId]
    if (([string]$edoc.unid).ToUpperInvariant() -eq ([string]$odoc.unid).ToUpperInvariant()) {
        $stats.unid_exact++
    }
    else {
        $stats.unid_mismatch++
        Add-Example 'unid' ([uint32]$noteId) '' ([string]$odoc.unid) ([string]$edoc.unid)
    }

    $efields = @($edoc.fields)
    $used = New-Object 'bool[]' $efields.Count
    $oracleNames = @{}
    foreach ($group in (@($odoc.items) | Group-Object -Property name)) {
        $name = [string]$group.Name
        $oracleNames[$name] = $true
        $items = @($group.Group)
        $type = [int]$items[0].type
        $system = Is-SystemField $name

        $candidateIndexes = @()
        for ($i = 0; $i -lt $efields.Count; $i++) {
            if ($efields[$i].name -ceq $name) { $candidateIndexes += $i }
        }
        if ($candidateIndexes.Count -eq 0) {
            $stats.fields_missing++
            if ($system) { $stats.system_missing++ } else { $stats.business_missing++ }
            Add-Example 'missing_field' ([uint32]$noteId) $name (Short-Text $items[0].text) ''
            continue
        }

        # 1282 is a mail header field: text, or a time for date headers. Date
        # lists are not compared here.
        $isTime = @($candidateIndexes | Where-Object { $null -ne $efields[$_].value -and $efields[$_].value -isnot [array] -and $efields[$_].value.iso }).Count -gt 0
        if ($type -eq 1280 -or $type -eq 1074 -or ($type -eq 1282 -and -not $isTime)) {
            $stats.export_fields_compared++
            $originalOracleTexts = @($items | ForEach-Object { Normalize-Text ([string]$_.text) } | Select-Object -Unique)
            # Notes' Items enumeration returns the first value for duplicate
            # field names (e.g. repeated `history` items), so only distinct
            # oracle texts can be compared reliably.
            foreach ($oracleText in $originalOracleTexts) {
                $matched = $false
                $seenExport = @()
                foreach ($ci in $candidateIndexes) {
                    $exportText = Export-Text $efields[$ci].value
                    if ($null -eq $exportText) { $seenExport += '<null>'; continue }
                    $exportText = Normalize-Text $exportText
                    $seenExport += $exportText
                    if ($exportText -ceq $oracleText) {
                        if (-not $used[$ci]) {
                            $used[$ci] = $true
                            $matched = $true
                            break
                        }
                    }
                }
                if ($matched) {
                    $stats.values_matched++
                    if ($oracleText -match '[^\x00-\x7F]') { $stats.non_ascii_matches++ }
                    if ($system) { $stats.system_matched++ } else { $stats.business_matched++ }
                }
                else {
                    $stats.values_mismatched++
                    if ($system) { $stats.system_mismatched++ } else { $stats.business_mismatched++ }
                    Add-Example 'text_mismatch' ([uint32]$noteId) $name (Short-Text $oracleText) (Short-Text ($seenExport -join ' || '))
                }
            }
        }
        elseif ($type -eq 768) {
            # NotesItem.Type 768 is also reported for number ranges/lists whose
            # text is "a;b" or "a - b". Only compare scalar number exports.
            $numericCandidates = @($candidateIndexes | Where-Object { $efields[$_].effective_kind -eq 'number' })
            if ($numericCandidates.Count -eq 0) {
                $key = 'number_range_or_non_scalar'
                if (-not $stats.skipped_by_type.Contains($key)) { $stats.skipped_by_type[$key] = 0 }
                $stats.skipped_by_type[$key]++
                continue
            }
            $stats.export_fields_compared++
            $oracleNumber = 0.0
            $parsed = [double]::TryParse(
                ([string]$items[0].text),
                [Globalization.NumberStyles]::Float,
                [Globalization.CultureInfo]::InvariantCulture,
                [ref]$oracleNumber
            )
            if (-not $parsed) {
                $parsed = [double]::TryParse(
                    ([string]$items[0].text),
                    [Globalization.NumberStyles]::Float,
                    [Globalization.CultureInfo]::CurrentCulture,
                    [ref]$oracleNumber
                )
            }
            $matched = $false
            $seenExport = @()
            foreach ($ci in $candidateIndexes) {
                $exportValue = $efields[$ci].value
                $seenExport += [string]$exportValue
                if (-not $parsed -or $null -eq $exportValue) { continue }
                $exportNumber = [double]$exportValue
                if ([Math]::Abs($exportNumber - $oracleNumber) -le 1e-9 * [Math]::Max(1.0, [Math]::Abs($oracleNumber))) {
                    if (-not $used[$ci]) {
                        $used[$ci] = $true
                        $matched = $true
                        break
                    }
                }
            }
            if ($matched) {
                $stats.values_matched++
                if ($system) { $stats.system_matched++ } else { $stats.business_matched++ }
            }
            else {
                $stats.values_mismatched++
                if ($system) { $stats.system_mismatched++ } else { $stats.business_mismatched++ }
                Add-Example 'number_mismatch' ([uint32]$noteId) $name (Short-Text $items[0].text) (Short-Text ($seenExport -join ' || '))
            }
        }
        elseif (($type -eq 1024 -or $type -eq 1282) -and $isTime) {
            # Notes renders times in the local zone with the user's formats and
            # without fractions of a second.
            $oracleTime = [datetime]::MinValue
            $matched = $false
            $seenExport = @()
            if ([datetime]::TryParse([string]$items[0].text, [Globalization.CultureInfo]::CurrentCulture, [Globalization.DateTimeStyles]::None, [ref]$oracleTime)) {
                foreach ($ci in $candidateIndexes) {
                    if ($null -eq $efields[$ci].value) { continue }
                    $local = [datetimeoffset]::Parse([string]$efields[$ci].value.iso, [Globalization.CultureInfo]::InvariantCulture).LocalDateTime
                    $seenExport += $local.ToString('s')
                    if (-not $used[$ci] -and $local.ToString('s') -eq $oracleTime.ToString('s')) {
                        $used[$ci] = $true
                        $matched = $true
                        break
                    }
                }
            }
            if ($matched) { $stats.times_matched++ }
            else {
                $stats.times_mismatched++
                Add-Example 'time_mismatch' ([uint32]$noteId) $name (Short-Text $items[0].text) ($seenExport -join ' || ')
            }
        }
        else {
            $key = [string]$type
            if (-not $stats.skipped_by_type.Contains($key)) { $stats.skipped_by_type[$key] = 0 }
            $stats.skipped_by_type[$key]++
        }
    }

    for ($i = 0; $i -lt $efields.Count; $i++) {
        if (-not $oracleNames.ContainsKey([string]$efields[$i].name)) {
            $stats.extra_export_fields++
            Add-Example 'extra_export_field' ([uint32]$noteId) ([string]$efields[$i].name) '' (Short-Text $efields[$i].value)
        }
        elseif (-not $used[$i]) {
            $stats.export_fields_not_checked++
        }
    }
}

$stats.extra_documents = @($exDocs.Keys | Where-Object { -not $orDocs.ContainsKey([int64]$_) }).Count

if ($ReportJson) {
    $stats | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $ReportJson -Encoding utf8
}

"oracle=$($stats.oracle_documents) export=$($stats.export_documents) missing_docs=$($stats.missing_documents) extra_docs=$($stats.extra_documents)"
"UNIDs exact=$($stats.unid_exact) mismatch=$($stats.unid_mismatch)"
"values matched=$($stats.values_matched) mismatched=$($stats.values_mismatched); missing fields=$($stats.fields_missing); extra export fields=$($stats.extra_export_fields)"
"export fields not value-checked (binary/time/rich text or unexposed duplicate values)=$($stats.export_fields_not_checked)"
"non-ASCII texts matched exactly=$($stats.non_ascii_matches); times matched=$($stats.times_matched) mismatched=$($stats.times_mismatched)"
"business matched=$($stats.business_matched) mismatched=$($stats.business_mismatched) missing=$($stats.business_missing)"
"system matched=$($stats.system_matched) mismatched=$($stats.system_mismatched) missing=$($stats.system_missing)"
"skipped item types (not value-compared): " + (($stats.skipped_by_type.GetEnumerator() | Sort-Object Name | ForEach-Object { "$($_.Name)=$($_.Value)" }) -join ', ')
$stats.examples | Select-Object -First $MaxExamples | Format-Table -Wrap -AutoSize
