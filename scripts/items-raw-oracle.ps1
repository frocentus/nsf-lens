param([Parameter(Mandatory = $true)][string]$DatabasePath,
      [Parameter(Mandatory = $true)][string]$NoteIdFile,
      [Parameter(Mandatory = $true)][string]$OutFile,
      [string]$NotesDir = 'C:\HCL\Notes')

# Writes one line per item of the listed notes (hex note IDs) as Notes holds it
# in memory: note ID, item name, type, value size and SHA-256 without the type
# word. Covers every item type and note class. Use on copies only.
$ErrorActionPreference = 'Stop'
$session = New-Object -Com 'Lotus.NotesSession'
$session.Initialize()
$dll = (Join-Path $NotesDir 'nnotes.dll').Replace('\', '\\')
Add-Type -TypeDefinition @"
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Security.Cryptography;
public static class Raw {
  const string D = "$dll";
  [StructLayout(LayoutKind.Sequential)] public struct BlockId { public uint pool; public ushort block; }
  [DllImport(D)] static extern ushort NSFDbOpen(byte[] path, out uint h);
  [DllImport(D)] static extern ushort NSFDbClose(uint h);
  [DllImport(D)] static extern ushort NSFNoteOpenExt(uint db, uint id, uint flags, out uint note);
  [DllImport(D)] static extern ushort NSFNoteClose(uint note);
  [DllImport(D)] static extern ushort NSFItemInfo(uint note, IntPtr name, ushort len, out BlockId item, out ushort type, out BlockId value, out uint vlen);
  [DllImport(D)] static extern ushort NSFItemInfoNext(uint note, BlockId prev, IntPtr name, ushort len, out BlockId item, out ushort type, out BlockId value, out uint vlen);
  [DllImport(D)] static extern void NSFItemQuery(uint note, BlockId item, byte[] name, ushort size, out ushort nameLen, out ushort flags, out ushort type, out BlockId value, out uint vlen);
  [DllImport(D)] static extern IntPtr OSLockObject(uint h);
  [DllImport(D)] static extern int OSUnlockObject(uint h);
  [DllImport(D)] static extern uint OSTranslate32(ushort mode, byte[] i, uint il, byte[] o, uint ol);
  static string Utf(byte[] b, int len) { // LMBCS to UTF-8 with Notes itself
    if (len == 0) return "";
    var o = new byte[len * 4 + 16]; uint n = OSTranslate32(22, b, (uint)len, o, (uint)o.Length);
    return Encoding.UTF8.GetString(o, 0, (int)n);
  }
  public static string[] Run(string path, string[] ids) {
    var o = new List<string>(); uint db, note; var sha = SHA256.Create();
    ushort s = NSFDbOpen(Encoding.ASCII.GetBytes(path + "\0"), out db); if (s != 0) throw new Exception("open 0x" + s.ToString("X4"));
    foreach (var id in ids) {
      s = NSFNoteOpenExt(db, Convert.ToUInt32(id, 16), 0x03000000, out note);
      if (s != 0) { o.Add(id + "\tERR open 0x" + s.ToString("X4")); continue; }
      BlockId item, value; ushort type; uint len;
      s = NSFItemInfo(note, IntPtr.Zero, 0, out item, out type, out value, out len);
      while (s == 0) {
        var nb = new byte[256]; ushort nl, fl, ty; BlockId v2; uint l2;
        NSFItemQuery(note, item, nb, 256, out nl, out fl, out ty, out v2, out l2);
        var data = new byte[len >= 2 ? len - 2 : 0];
        if (data.Length > 0) {
          IntPtr p = OSLockObject(value.pool);
          Marshal.Copy(new IntPtr(p.ToInt64() + value.block + 2), data, 0, data.Length);
          OSUnlockObject(value.pool);
        }
        o.Add(id + "\t" + Utf(nb, nl) + "\t" + type.ToString("X4") + "\t" + data.Length + "\t" + BitConverter.ToString(sha.ComputeHash(data)).Replace("-", "").ToLowerInvariant());
        var prev = item; s = NSFItemInfoNext(note, prev, IntPtr.Zero, 0, out item, out type, out value, out len);
      }
      NSFNoteClose(note);
    }
    NSFDbClose(db); return o.ToArray();
  }
}
"@
$ids = [string[]]@(Get-Content -LiteralPath $NoteIdFile | Where-Object { $_ })
$rows = [Raw]::Run((Resolve-Path -LiteralPath $DatabasePath).Path, $ids)
$full = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutFile)
[IO.File]::WriteAllLines($full, [string[]]$rows, (New-Object Text.UTF8Encoding $false))
"$($rows.Count) items in $($ids.Count) notes"
