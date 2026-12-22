param([Parameter(Mandatory = $true)][string]$TargetNsf,
      [Parameter(Mandatory = $true)][string]$SourceDir,
      [string]$NotesDir = 'C:\HCL\Notes')

# Creates a Notes-owned database with one document per compression type
# (0 none, 1 Huffman, 2 LZ1), each holding every file of $SourceDir. The files
# are attached with NSFNoteAttachFile because COM offers no choice of the type.
$ErrorActionPreference = 'Stop'
$target = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($TargetNsf)
if (Test-Path -LiteralPath $target) { throw "refusing to overwrite $target" }
$files = [string[]]@(Get-ChildItem -LiteralPath $SourceDir -File | Sort-Object Name | ForEach-Object FullName)

$session = New-Object -Com 'Lotus.NotesSession'
$session.Initialize()
$db = $session.GetDbDirectory('').CreateDatabase($target, $true)
if ($null -eq $db -or -not $db.IsOpen) { throw 'CreateDatabase failed' }
$db.SetOption(65, $true)   # DBOPT_LZ1: allow LZ1 attachments
$dll = (Join-Path $NotesDir 'nnotes.dll').Replace('\', '\\')
Add-Type -TypeDefinition @"
using System; using System.IO; using System.Runtime.InteropServices;
public static class Att {
  const string D = "$dll";
  [DllImport(D)] static extern ushort OSTranslate(ushort mode, byte[] i, ushort il, byte[] o, ushort ol);
  [DllImport(D)] static extern ushort NSFDbOpen(byte[] path, out uint h);
  [DllImport(D)] static extern ushort NSFDbClose(uint h);
  [DllImport(D)] static extern ushort NSFNoteCreate(uint db, out uint note);
  [DllImport(D)] static extern ushort NSFItemSetText(uint note, byte[] name, byte[] text, ushort len);
  [DllImport(D)] static extern ushort NSFNoteAttachFile(uint note, byte[] item, ushort il, byte[] path, byte[] orig, ushort enc);
  [DllImport(D)] static extern ushort NSFNoteUpdate(uint note, ushort flags);
  [DllImport(D)] static extern ushort NSFNoteClose(uint note);
  static byte[] L(string s) {
    var i = System.Text.Encoding.Unicode.GetBytes(s); var o = new byte[2048];
    int n = OSTranslate(23, i, (ushort)i.Length, o, 2047); var r = new byte[n + 1]; Array.Copy(o, r, n); return r;
  }
  static void C(ushort s, string what) { if ((s & 0x3FFF) != 0) throw new Exception(what + " status 0x" + (s & 0x3FFF).ToString("X4")); }
  public static void Run(string dbPath, string[] files) {
    uint db, note; C(NSFDbOpen(L(dbPath), out db), "open");
    for (ushort c = 0; c < 3; c++) {
      C(NSFNoteCreate(db, out note), "create");
      var t = L("compression" + c); C(NSFItemSetText(note, L("Case"), t, (ushort)(t.Length - 1)), "text");
      foreach (var f in files) {
        var item = L("`$FILE");
        ushort s = NSFNoteAttachFile(note, item, (ushort)(item.Length - 1), L(f), L(Path.GetFileName(f)), c);
        if ((s & 0x3FFF) != 0) Console.WriteLine("attach " + Path.GetFileName(f) + " c=" + c + " status 0x" + (s & 0x3FFF).ToString("X4"));
      }
      C(NSFNoteUpdate(note, 0), "update"); NSFNoteClose(note);
    }
    NSFDbClose(db);
  }
}
"@
[Att]::Run($target, $files)
"created $target with $($files.Count) files x 3"
