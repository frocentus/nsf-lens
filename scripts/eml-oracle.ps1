param([Parameter(Mandatory = $true)][string]$Nsf,
      [Parameter(Mandatory = $true)][string]$OutDir,
      [string]$NotesDir = 'C:\HCL\Notes')

# Writes each document of a copy of a database as Notes itself does it:
# <note id>.eml with MIMEEMLExport3 and <note id>.stream with MIMEStreamRead.
$ErrorActionPreference = 'Stop'
$Nsf = (Resolve-Path -LiteralPath $Nsf).Path
$OutDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutDir)
$null = New-Item -ItemType Directory -Force $OutDir
$session = New-Object -Com 'Lotus.NotesSession'
$session.Initialize()
$db = $session.GetDatabase('', $Nsf, $false)
$ids = New-Object Collections.Generic.List[string]
$all = $db.AllDocuments
$doc = $all.GetFirstDocument()
while ($null -ne $doc) { $ids.Add($doc.NoteID); $doc = $all.GetNextDocument($doc) }
$dll = (Join-Path $NotesDir 'nnotes.dll').Replace('\', '\\')
Add-Type -TypeDefinition @"
using System; using System.IO; using System.Text; using System.Runtime.InteropServices;
public static class Eml {
  const string D = "$dll";
  [DllImport(D)] static extern ushort NSFDbOpen(byte[] path, out uint h);
  [DllImport(D)] static extern ushort NSFDbClose(uint h);
  [DllImport(D)] static extern ushort NSFNoteOpenExt(uint db, uint id, uint flags, out uint note);
  [DllImport(D)] static extern ushort NSFNoteClose(uint note);
  [DllImport(D)] static extern ushort MIMEStreamOpen(uint note, byte[] item, ushort len, uint flags, out IntPtr h);
  [DllImport(D)] static extern int MIMEStreamRead(byte[] data, out uint len, uint max, IntPtr h);
  [DllImport(D)] static extern void MIMEStreamClose(IntPtr h);
  [DllImport(D)] static extern ushort MIMEEMLExport3(byte[] db, uint id, byte[] file, int overwrite);
  static byte[] A(string s) { return Encoding.Default.GetBytes(s + "\0"); }
  public static string Stream(string dbPath, uint id, string file) {
    uint db, note; ushort s = NSFDbOpen(A(dbPath), out db); if (s != 0) return "open " + s;
    try {
      s = NSFNoteOpenExt(db, id, 0x03000000, out note); if (s != 0) return "note " + s;
      IntPtr h; s = MIMEStreamOpen(note, A("Body"), 4, 0x31, out h);
      if (s != 0) { NSFNoteClose(note); return "stream " + (s & 0x3FFF); }
      using (var f = File.Create(file)) {
        var buffer = new byte[16384];
        while (true) {
          uint n; int r = MIMEStreamRead(buffer, out n, 16384, h);
          if (r == 2) { MIMEStreamClose(h); NSFNoteClose(note); return "read"; }
          f.Write(buffer, 0, (int)n);
          if (r == 1) break;
        }
      }
      MIMEStreamClose(h); NSFNoteClose(note); return "ok";
    } finally { NSFDbClose(db); }
  }
  public static string Export(string dbPath, uint id, string file) {
    ushort s = MIMEEMLExport3(A(dbPath), id, A(file), 1); return s == 0 ? "ok" : "error " + (s & 0x3FFF);
  }
}
"@
foreach ($id in $ids) {
    $number = [Convert]::ToUInt32($id, 16)
    $stream = [Eml]::Stream($Nsf, $number, (Join-Path $OutDir "$id.stream"))
    $export = [Eml]::Export($Nsf, $number, (Join-Path $OutDir "$id.eml"))
    "$id stream=$stream export=$export"
}
