param([Parameter(Mandatory = $true)][string]$DatabasePath,
      [Parameter(Mandatory = $true)][string]$NoteIdFile,
      [Parameter(Mandatory = $true)][string]$OutFile,
      [string]$NotesDir = 'C:\HCL\Notes')

# Lets Notes extract every $FILE item of the listed notes (hex note IDs) and
# writes "note ID, size, SHA-256" per file; the extracted files are deleted
# again. Covers design notes, which COM's ExtractFile does not. Use on copies
# only.
$ErrorActionPreference = 'Stop'
$session = New-Object -Com 'Lotus.NotesSession'
$session.Initialize()
$dll = (Join-Path $NotesDir 'nnotes.dll').Replace('\', '\\')
Add-Type -TypeDefinition @"
using System; using System.IO; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class Ext {
  const string D = "$dll";
  [StructLayout(LayoutKind.Sequential)] public struct BlockId { public uint pool; public ushort block; }
  [DllImport(D)] static extern ushort NSFDbOpen(byte[] path, out uint h);
  [DllImport(D)] static extern ushort NSFDbClose(uint h);
  [DllImport(D)] static extern ushort NSFNoteOpenExt(uint db, uint id, uint flags, out uint note);
  [DllImport(D)] static extern ushort NSFNoteClose(uint note);
  [DllImport(D)] static extern ushort NSFItemInfo(uint note, byte[] name, ushort len, out BlockId item, out ushort type, out BlockId value, out uint vlen);
  [DllImport(D)] static extern ushort NSFItemInfoNext(uint note, BlockId prev, byte[] name, ushort len, out BlockId item, out ushort type, out BlockId value, out uint vlen);
  [DllImport(D)] static extern ushort NSFNoteExtractFile(uint note, BlockId item, byte[] file, IntPtr key);
  static byte[] A(string s) { return System.Text.Encoding.ASCII.GetBytes(s + "\0"); }
  public static string[] Run(string dbPath, string[] ids, string tmp) {
    var o = new List<string>(); uint db, note; var name = A("`$FILE"); ushort nl = 5;
    ushort s = NSFDbOpen(A(dbPath), out db); if (s != 0) throw new Exception("open 0x" + s.ToString("X4"));
    foreach (var id in ids) {
      // OPEN_RAW_MIME: otherwise Notes converts MIME items and invents `$FILE items.
      s = NSFNoteOpenExt(db, Convert.ToUInt32(id, 16), 0x03000000, out note);
      if (s != 0) { o.Add(id + "\tERR\topen 0x" + s.ToString("X4")); continue; }
      BlockId item, value; ushort type; uint len;
      s = NSFItemInfo(note, name, nl, out item, out type, out value, out len);
      while (s == 0) {
        if (type == 3) {
          File.Delete(tmp); s = NSFNoteExtractFile(note, item, A(tmp), IntPtr.Zero);
          if (s != 0) o.Add(id + "\tERR\textract 0x" + s.ToString("X4"));
          else using (var f = File.OpenRead(tmp)) using (var h = System.Security.Cryptography.SHA256.Create())
            o.Add(id + "\t" + f.Length + "\t" + BitConverter.ToString(h.ComputeHash(f)).Replace("-", "").ToLowerInvariant());
        } else o.Add(id + "\tTYPE\t" + type);
        var prev = item;
        s = NSFItemInfoNext(note, prev, name, nl, out item, out type, out value, out len);
      }
      NSFNoteClose(note);
    }
    NSFDbClose(db); File.Delete(tmp); return o.ToArray();
  }
}
"@
$tmp = Join-Path ([IO.Path]::GetTempPath()) ("nsf-lens-" + [guid]::NewGuid().ToString('N') + '.bin')
$ids = [string[]]@(Get-Content -LiteralPath $NoteIdFile | Where-Object { $_ })
$rows = [Ext]::Run((Resolve-Path -LiteralPath $DatabasePath).Path, $ids, $tmp)
$full = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutFile)
[IO.File]::WriteAllLines($full, [string[]]$rows, (New-Object Text.UTF8Encoding $false))
"$($rows.Count) rows for $($ids.Count) notes"
