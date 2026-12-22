param([Parameter(Mandatory = $true)][string]$OutputPath, [int]$Documents = 120)

# Creates a database for the writer tests: documents with short text, number
# and list values, responses, and a sorted view. Synthetic data only.
$ErrorActionPreference = 'Stop'
$full = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputPath)
if (Test-Path -LiteralPath $full) { throw "$full already exists" }
$session = New-Object -Com 'Lotus.NotesSession'
$session.Initialize()
$db = $session.GetDbDirectory('').CreateDatabase($full, $true)
$db.Title = 'Synthetic edit seed'
$parent = $null
for ($n = 1; $n -le $Documents; $n++) {
    $doc = $db.CreateDocument()
    [void]$doc.ReplaceItemValue('Form', 'Synthetic')
    [void]$doc.ReplaceItemValue('Number', [double]$n)
    [void]$doc.ReplaceItemValue('Case', "Dokument $n")
    [void]$doc.ReplaceItemValue('List', [string[]]@('eins', 'zwei', 'drei'))
    [void]$doc.ReplaceItemValue('Filler', 'x' * (100 + 37 * $n % 300))
    if ($n % 10 -eq 0) { [void]$doc.MakeResponse($parent) }
    if (-not $doc.Save($true, $false)) { throw "save $n" }
    if ($n % 10 -eq 1) { $parent = $doc }
}
$view = $db.CreateView('ByCase', 'SELECT @All')
$column = $view.CreateColumn(1, 'Case', 'Case')
$column.IsSorted = $true
$view.Refresh()
"$($db.AllDocuments.Count) documents, $($view.EntryCount) view entries"
