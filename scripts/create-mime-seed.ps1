param([Parameter(Mandatory = $true)][string]$TargetNsf,
      [Parameter(Mandatory = $true)][string]$EmlDir,
      [string]$NotesDir = 'C:\HCL\Notes')

# Creates a Notes-owned database with one document per .eml file. Notes itself
# turns each message into items (MIMEStreamItemize), as it does for mail.
$ErrorActionPreference = 'Stop'
$target = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($TargetNsf)
if (Test-Path -LiteralPath $target) { throw "refusing to overwrite $target" }
$files = [string[]]@(Get-ChildItem -LiteralPath $EmlDir -Filter *.eml | Sort-Object Name | ForEach-Object FullName)
$session = New-Object -Com 'Lotus.NotesSession'
$session.Initialize()
$db = $session.GetDbDirectory('').CreateDatabase($target, $true)
if ($null -eq $db -or -not $db.IsOpen) { throw 'CreateDatabase failed' }
$dll = (Join-Path $NotesDir 'nnotes.dll').Replace('\', '\\')
Add-Type -TypeDefinition @"
using System; using System.IO; using System.Text; using System.Runtime.InteropServices;
public static class Mime {
  const string D = "$dll";
  [DllImport(D)] static extern ushort NSFDbOpen(byte[] path, out uint h);
  [DllImport(D)] static extern ushort NSFDbClose(uint h);
  [DllImport(D)] static extern ushort NSFNoteCreate(uint db, out uint note);
  [DllImport(D)] static extern ushort NSFItemSetText(uint note, byte[] name, byte[] text, ushort len);
  [DllImport(D)] static extern ushort NSFNoteUpdate(uint note, ushort flags);
  [DllImport(D)] static extern ushort NSFNoteClose(uint note);
  [DllImport(D)] static extern ushort MIMEStreamOpen(uint note, byte[] item, ushort len, uint flags, out IntPtr h);
  [DllImport(D)] static extern int MIMEStreamWrite(byte[] data, uint len, IntPtr h);
  [DllImport(D)] static extern ushort MIMEStreamItemize(uint note, byte[] item, ushort len, uint flags, IntPtr h);
  [DllImport(D)] static extern void MIMEStreamClose(IntPtr h);
  static byte[] A(string s) { return Encoding.ASCII.GetBytes(s + "\0"); }
  static void C(int s, string what) { if (s != 0) throw new Exception(what + " status 0x" + s.ToString("X4")); }
  public static void Run(string dbPath, string[] files) {
    uint db, note; C(NSFDbOpen(A(dbPath), out db), "open");
    foreach (var f in files) {
      C(NSFNoteCreate(db, out note), "create");
      var t = A(Path.GetFileNameWithoutExtension(f)); C(NSFItemSetText(note, A("Case"), t, (ushort)(t.Length - 1)), "case");
      var memo = A("Memo"); C(NSFItemSetText(note, A("Form"), memo, 4), "form");
      IntPtr h; C(MIMEStreamOpen(note, A("Body"), 4, 2, out h), "stream");
      var data = File.ReadAllBytes(f);
      for (int at = 0; at < data.Length; at += 16384) {
        var part = new byte[Math.Min(16384, data.Length - at)]; Array.Copy(data, at, part, 0, part.Length);
        C(MIMEStreamWrite(part, (uint)part.Length, h), "write " + f);
      }
      C(MIMEStreamItemize(note, A("Body"), 4, 6, h), "itemize " + f);
      MIMEStreamClose(h);
      C(NSFNoteUpdate(note, 0), "update"); NSFNoteClose(note);
    }
    NSFDbClose(db);
  }
}
"@
[Mime]::Run($target, $files)
"created $target with $($files.Count) messages"

# Entities built through COM can declare any transfer encoding, which the
# importer above normalizes. One document per encoding and size.
$session.ConvertMime = $false
$db = $session.GetDatabase('', $target)
$rng = New-Object Random 5
$small = New-Object byte[] 300; $rng.NextBytes($small)
$large = New-Object byte[] 90000; $rng.NextBytes($large)
$wrap = [Base64FormattingOptions]::InsertLineBreaks
$cases = @(
    @('com-small-base64', [Text.Encoding]::ASCII.GetBytes([Convert]::ToBase64String($small, $wrap)), 'application/octet-stream; name="klein.bin"', 1727),
    @('com-large-base64', [Text.Encoding]::ASCII.GetBytes([Convert]::ToBase64String($large, $wrap)), 'application/octet-stream; name="gross.bin"', 1727),
    @('com-large-binary', $large, 'application/octet-stream', 1730),
    @('com-large-qp', [Text.Encoding]::ASCII.GetBytes("Gr=C3=B6=C3=9Fe =3D 1=`r`n ohne Umbruch`r`n" * 3000), 'text/plain; charset=UTF-8', 1726),
    @('com-custom-type', $small, 'application/x-synthetic', 1730)
)
foreach ($case in $cases) {
    $doc = $db.CreateDocument()
    [void]$doc.ReplaceItemValue('Case', $case[0])
    $entity = $doc.CreateMIMEEntity('Data')
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ('nsf-lens-' + [guid]::NewGuid().ToString('N'))
    [IO.File]::WriteAllBytes($tmp, [byte[]]$case[1])
    $stream = $session.CreateStream()
    if (-not $stream.Open($tmp, 'binary')) { throw 'stream' }
    $entity.SetContentFromBytes($stream, $case[2], $case[3])
    $stream.Close()
    [void]$doc.CloseMIMEEntities($true, 'Data')
    [void]$doc.Save($true, $false, $false)
    Remove-Item -LiteralPath $tmp
}
"added $($cases.Count) documents through COM"
