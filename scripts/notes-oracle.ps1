param(
    [Parameter(Mandatory = $true)][string]$DatabasePath,
    [string]$Fields = 'Form,Subject',
    [switch]$AllItems,
    [switch]$Json
)

# Read-only Notes COM oracle. Run with Windows PowerShell (powershell.exe), which
# is STA by default:
#   powershell -NoProfile -File scripts\notes-oracle.ps1 -DatabasePath copy.nsf
#
# Use the versioned program ID Lotus.NotesSession and Initialize(). The
# unversioned "Notes.NotesSession" ProgID returned an object without usable
# members in this installation until the versioned one was used.
$ErrorActionPreference = 'Stop'
$fieldList = @($Fields -split ',' | ForEach-Object { $_.Trim() } | Where-Object { $_ })
$session = New-Object -Com 'Lotus.NotesSession'
$session.Initialize()
# Otherwise COM converts MIME bodies to rich text on access and reports items
# ($FILE, an extended $MIMETrack) that are not stored in the note.
$session.ConvertMime = $false
# The redirected console default is the OEM code page, which loses characters.
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
$db = $session.GetDatabase('', (Resolve-Path -LiteralPath $DatabasePath).Path)
if ($null -eq $db -or -not $db.IsOpen) {
    throw "Notes could not open $DatabasePath"
}

$documents = @()
$collection = $db.AllDocuments
$doc = $collection.GetFirstDocument()
while ($null -ne $doc) {
    $values = [ordered]@{}
    foreach ($field in $fieldList) {
        $item = $doc.GetFirstItem($field)
        if ($null -ne $item) {
            $values[$field] = [string]$item.Text
        }
        else {
            $values[$field] = $null
        }
    }
    $documents += [pscustomobject]@{
        note_id    = [string]$doc.NoteID
        unid       = [string]$doc.UniversalID
        item_count = [int]$doc.Items.Count
        deleted    = [bool]$doc.IsDeleted
        fields     = [pscustomobject]$values
        items      = if ($AllItems) {
            $items = @()
            foreach ($notesItem in $doc.Items) {
                $text = $null
                try { $text = [string]$notesItem.Text } catch { }
                $items += [pscustomobject]@{
                    name         = [string]$notesItem.Name
                    type         = [int]$notesItem.Type
                    value_length = [int]$notesItem.ValueLength
                    is_summary   = [bool]$notesItem.IsSummary
                    text         = $text
                }
            }
            $items
        } else { $null }
    }
    $doc = $collection.GetNextDocument($doc)
}

$views = @()
foreach ($view in $db.Views) {
    $views += [pscustomobject]@{
        name        = [string]$view.Name
        entry_count = [int]$view.EntryCount
    }
}

$result = [pscustomobject]@{
    path            = (Resolve-Path -LiteralPath $DatabasePath).Path
    size            = [int64]$db.Size
    all_documents   = [int]$db.AllDocuments.Count
    iterated        = $documents.Count
    notes_version   = ([string]$session.NotesVersion).Trim()
    views           = $views
    documents       = $documents
}

if ($Json) {
    $result | ConvertTo-Json -Depth 7
}
else {
    "DOCS`t$($result.iterated)`tSIZE`t$($result.size)"
    "NOTEID`tUNID`tITEMS`tDELETED`t" + ($fieldList -join "`t")
    foreach ($d in $documents) {
        $fields = @($fieldList | ForEach-Object {
            $v = $d.fields.$_
            if ($null -eq $v) { '' } else { ($v -replace "[`t`r`n]", ' ') }
        })
        "0x$($d.note_id)`t$($d.unid)`t$($d.item_count)`t$($d.deleted)`t" + ($fields -join "`t")
    }
}
