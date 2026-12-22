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
    if ($field -eq '@UniversalID') {
        # The index must lead from the universal ID to the note and back.
        $doc = $db.GetDocumentByUNID($expected)
        if ($doc.NoteID -eq $id -and $db.GetDocumentByID($id).UniversalID -ceq $expected) { $ok++ }
        else { $bad++; "universal ID of $id leads to $($doc.NoteID)" }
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
    $entries = 0; $old = 0
    $doc = $v.GetFirstDocument()
    while ($null -ne $doc) {
        $entries++
        if ([string]$doc.ColumnValues[0] -cne [string]$doc.GetItemValue('Case')[0]) { $old++ }
        $doc = $v.GetNextDocument($doc)
    }
    "view entries $entries, with an old value $old"
}
