param(
    [Parameter(Mandatory = $true)][string]$ExportJson,
    [Parameter(Mandatory = $true)][string]$SourceNsf,
    [Parameter(Mandatory = $true)][string]$TargetNsf,
    [string]$ReportJson
)

# W0 prototype: re-create exported documents through the Notes COM API in a new
# empty copy of the source database. No NSF bytes are written directly.
#
# v0 field scope: unique business fields (name must not start with "$") whose
# effective kind is text, text_list or number. Rich text, binary fields, ranges,
# time values, duplicate-named fields and malformed unnamed items are skipped
# and counted in the report.
$ErrorActionPreference = 'Stop'
$exportPath = (Resolve-Path -LiteralPath $ExportJson).Path
$sourcePath = (Resolve-Path -LiteralPath $SourceNsf).Path
$targetPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($TargetNsf)

if (Test-Path -LiteralPath $targetPath) {
    throw "Target already exists, refusing to overwrite: $targetPath"
}
$targetDir = Split-Path -Parent $targetPath
if ($targetDir -and -not (Test-Path -LiteralPath $targetDir)) {
    New-Item -ItemType Directory -Force -Path $targetDir | Out-Null
}

$export = Get-Content -LiteralPath $exportPath -Raw | ConvertFrom-Json
if ($export.format -ne 'nsf-lens-export/v1') {
    throw "Unsupported export format: $($export.format)"
}

$session = New-Object -Com 'Lotus.NotesSession'
$session.Initialize()
$source = $session.GetDatabase('', $sourcePath)
if ($null -eq $source -or -not $source.IsOpen) { throw "Notes could not open source $sourcePath" }

# CreateCopy copies design, ACL and title but no documents. This is the empty
# target scaffold for the import.
$target = $source.CreateCopy('', $targetPath)
if ($null -eq $target -or -not $target.IsOpen) { throw "CreateCopy failed for $targetPath" }

$stats = [ordered]@{
    target               = $targetPath
    created_documents    = 0
    fields_imported      = 0
    skipped_system       = 0
    skipped_unsupported  = 0
    skipped_unnamed      = 0
    skipped_duplicate    = 0
    skipped_null         = 0
    save_failures        = 0
    skipped_by_kind      = [ordered]@{}
}
$documentMap = @()

foreach ($edoc in @($export.documents)) {
    $doc = $target.CreateDocument()
    $seen = New-Object 'System.Collections.Generic.HashSet[string]' ([System.StringComparer]::OrdinalIgnoreCase)
    $docFieldCount = 0

    # Form first: Notes uses it immediately for field/display defaults.
    # Keep the remaining fields in their original order; duplicate names rely
    # on the first occurrence and Sort-Object does not promise stable ties.
    $order = @()
    for ($i = 0; $i -lt $edoc.fields.Count; $i++) {
        if ($edoc.fields[$i].name -eq 'Form') { $order += $i }
    }
    for ($i = 0; $i -lt $edoc.fields.Count; $i++) {
        if ($edoc.fields[$i].name -ne 'Form') { $order += $i }
    }
    foreach ($fieldIndex in $order) {
        $field = $edoc.fields[$fieldIndex]
        $name = [string]$field.name
        $kind = [string]$field.effective_kind
        if ([string]::IsNullOrEmpty($name)) { $stats.skipped_unnamed++; continue }
        if ($name.StartsWith('$')) { $stats.skipped_system++; continue }
        if ($kind -notin @('text', 'text_list', 'number')) {
            $stats.skipped_unsupported++
            if (-not $stats.skipped_by_kind.Contains($kind)) { $stats.skipped_by_kind[$kind] = 0 }
            $stats.skipped_by_kind[$kind]++
            continue
        }
        if ($null -eq $field.value) { $stats.skipped_null++; continue }
        if (-not $seen.Add($name)) { $stats.skipped_duplicate++; continue }

        try {
            switch ($kind) {
                'text' {
                    [void]$doc.ReplaceItemValue($name, [string]$field.value)
                }
                'text_list' {
                    $values = [string[]]@($field.value | ForEach-Object { [string]$_ })
                    [void]$doc.ReplaceItemValue($name, $values)
                }
                'number' {
                    [void]$doc.ReplaceItemValue($name, [double]$field.value)
                }
            }
            $stats.fields_imported++
            $docFieldCount++
        }
        catch {
            $stats.save_failures++
            Write-Warning "Field '$name' in NoteID $($edoc.note_id_hex) failed: $($_.Exception.Message)"
        }
    }

    try {
        # COM signature observed via Get-Member: Save(force, createResponse,
        # markRead) with three required boolean arguments.
        $saved = $doc.Save($true, $false, $false)
        if ($saved -eq $false) { throw 'Save returned False' }
        $stats.created_documents++
        $documentMap += [pscustomobject]@{
            source_note_id_hex = $edoc.note_id_hex
            target_note_id_hex = [string]$doc.NoteID
            fields_imported    = $docFieldCount
        }
    }
    catch {
        $stats.save_failures++
        Write-Warning "Save of NoteID $($edoc.note_id_hex) failed: $($_.Exception.Message)"
    }
}

# Notes keeps the newly created documents visible in its in-memory database
# view, but an independent on-disk reader (and a fresh process) sees the
# document RRV only after Notes has committed a compacted/rewritten state.
# Compact() therefore is part of the W0 commit, not a cosmetic cleanup step.
try {
    $stats.compact_delta = [int]$target.Compact()
}
catch {
    $stats.compact_error = $_.Exception.Message
}
$stats.target_all_documents = [int]$target.AllDocuments.Count
$stats.document_map = $documentMap
if ($ReportJson) {
    $stats | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $ReportJson -Encoding utf8
}
$stats | ConvertTo-Json -Depth 8
