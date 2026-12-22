param([Parameter(Mandatory = $true)][string]$DatabasePath,
      [Parameter(Mandatory = $true)][string]$TruthPath,
      [string]$View)

# Compares values in Notes with the truth file of the nsf-writer example
# edit_many. With -View it also refreshes that view and compares its first
# column with the documents. Use on copies only.
$ErrorActionPreference = 'Stop'
$invariant = [Globalization.CultureInfo]::InvariantCulture

# How Notes shows a value in ISO 8601: moments in the local time zone, in the
# date format of this computer. Windows does the conversion, not nsf-core.
function Show-Time([string]$Iso) {
    $culture = [Globalization.CultureInfo]::CurrentCulture.DateTimeFormat
    if ($Iso -notmatch '-') { return [datetime]::ParseExact($Iso, 'HH:mm:ss', $invariant).ToString($culture.LongTimePattern) }
    if ($Iso -notmatch 'T') { return [datetime]::ParseExact($Iso, 'yyyy-MM-dd', $invariant).ToString($culture.ShortDatePattern) }
    $local = [datetimeoffset]::ParseExact($Iso, "yyyy-MM-dd'T'HH:mm:sszzz", $invariant).LocalDateTime
    $local.ToString("$($culture.ShortDatePattern) $($culture.LongTimePattern)")
}
$session = New-Object -Com 'Lotus.NotesSession'
$session.Initialize()
$db = $session.GetDatabase('', (Resolve-Path -LiteralPath $DatabasePath).Path, $false)
if ($null -eq $db -or -not $db.IsOpen) { throw 'Notes cannot open the database' }
$ok = 0; $bad = 0
foreach ($line in [IO.File]::ReadAllLines((Resolve-Path -LiteralPath $TruthPath).Path)) {
    $id, $field, $hex = $line.Split("`t")
    $expected = -join $(for ($i = 0; $i -lt $hex.Length; $i += 4) { [char][Convert]::ToInt32($hex.Substring($i, 4), 16) })
    if ($field -eq '@Deleted') {
        # Neither ID may lead to a document. By universal ID Notes finds the stub
        # of a document with responses, and by note ID as well from then on.
        $byId = $db.GetDocumentByID($id)
        $doc = $db.GetDocumentByUNID($expected)
        if (($null -eq $byId -or -not $byId.IsValid) -and ($null -eq $doc -or -not $doc.IsValid)) { $ok++ }
        else { $bad++; "$id is not deleted" }
        continue
    }
    if ($field -eq '@UniversalID') {
        # The index must lead from the universal ID to the note and back.
        $doc = $db.GetDocumentByUNID($expected)
        if ($doc.NoteID -eq $id -and $db.GetDocumentByID($id).UniversalID -ceq $expected) { $ok++ }
        else { $bad++; "universal ID of $id leads to $($doc.NoteID)" }
        continue
    }
    if ($field -eq '@Parent') {
        $doc = $db.GetDocumentByID($id)
        if ($doc.IsResponse -and $doc.ParentDocumentUNID -ceq $expected) { $ok++ }
        else { $bad++; "$id does not respond to $expected" }
        continue
    }
    if ($field -eq '@Responses') {
        # Notes takes them from the list in the note, and every one has to agree.
        # Deleted ones that have responses stay in it, as documents that are not valid.
        $doc = $db.GetDocumentByID($id); $unid = $doc.UniversalID; $valid = 0; $deleted = 0
        $list = $doc.Responses
        for ($i = 1; $i -le $list.Count; $i++) {
            $one = $list.GetNthDocument($i)
            if (-not $one.IsValid) { $deleted++ } elseif ($one.ParentDocumentUNID -ceq $unid) { $valid++ }
        }
        if ("$valid $deleted" -ceq $expected -and $valid + $deleted -eq $list.Count) { $ok++ }
        else { $bad++; "$id has $($list.Count) responses, $valid valid and $deleted deleted, instead of $expected" }
        continue
    }
    if ($field.StartsWith('@File ')) {
        # Notes itself has to find the file and write it to the disk.
        $file = $db.GetDocumentByID($id).GetAttachment($field.Substring(6))
        $target = [IO.Path]::GetTempFileName()
        $got = 'nothing'
        if ($null -ne $file) { [void]$file.ExtractFile($target); $got = (Get-FileHash -Algorithm SHA1 -LiteralPath $target).Hash.ToLower() }
        Remove-Item -LiteralPath $target
        if ($got -ceq $expected) { $ok++ } else { $bad++; "$id has another $field" }
        continue
    }
    if ($expected.StartsWith([string][char]2)) {
        $expected = ($expected.Substring(1).Split([char]1) | ForEach-Object {
            ($_.Split('/') | ForEach-Object { Show-Time $_ }) -join '-' }) -join ';'
        $item = $db.GetDocumentByID($id).GetFirstItem($field)
        if ($item.Type -eq 1024 -and $item.Text -ceq $expected) { $ok++ }
        else { $bad++; if ($bad -le 3) { "differs: $id $field, '$($item.Text)' instead of '$expected'" } }
        continue
    }
    if ($expected.StartsWith([string][char]3)) {
        # Rich text without formatting. GetUnformattedText has no wrapped lines.
        $item = $db.GetDocumentByID($id).GetFirstItem($field)
        $got = ([string]$item.GetUnformattedText()).Replace("`r`n", "`n")
        $expected = $expected.Substring(1)
        if ($item.Type -eq 1 -and $got -ceq $expected) { $ok++ }
        else { $bad++; if ($bad -le 3) { "differs: $id $field, $($got.Length) instead of $($expected.Length) characters" } }
        continue
    }
    $values = @($db.GetDocumentByID($id).GetItemValue($field))
    $got = if ($values[0] -is [double]) { $values[0].ToString($invariant) }
           else { ($values | ForEach-Object { ([string]$_).Replace("`r`n", "`n") }) -join [char]1 }
    if ($got -ceq $expected) { $ok++ }
    else { $bad++; if ($bad -le 3) { "differs: $id $field, $($got.Length) instead of $($expected.Length) characters" } }
}
"values equal $ok, different $bad; $($db.AllDocuments.Count) documents, $($db.PercentUsed) % used"
if ($View) {
    $v = $db.GetView($View)
    if ($null -eq $v) { throw "no view $View" }
    $v.AutoUpdate = $false
    $v.Refresh()
    $entries = 0; $old = 0; $long = 0
    $doc = $v.GetFirstDocument()
    while ($null -ne $doc) {
        $entries++
        # Views never show values that are not in the note record.
        $item = $doc.GetFirstItem('Case')
        if ($null -ne $item -and -not $item.IsSummary) { $long++; if ([string]$doc.ColumnValues[0] -ne '') { $old++ } }
        elseif ([string]$doc.ColumnValues[0] -cne [string]$doc.GetItemValue('Case')[0]) { $old++ }
        $doc = $v.GetNextDocument($doc)
    }
    "view entries $entries, with an old value $old; $long have a long text, which is empty in views"
}
