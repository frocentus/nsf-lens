param([Parameter(Mandatory = $true)][string]$DatabasePath,
      [Parameter(Mandatory = $true)][string]$NoteIdFile,
      [Parameter(Mandatory = $true)][string]$OutFile,
      [string]$NotesDir = 'C:\HCL\Notes')

# Lets Notes walk every rich text item of the listed notes (hex note IDs) and
# writes one line per item: note ID, item name, status, record count, SHA-256
# over all records, record list, and the text Notes makes of the item (base64 of
# UTF-8; a line length of 0 makes Notes loop forever). A record counts as "type word, length, bytes". Use on copies only.
$ErrorActionPreference = 'Stop'
$session = New-Object -Com 'Lotus.NotesSession'
$session.Initialize()
$dll = (Join-Path $NotesDir 'nnotes.dll').Replace('\', '\\')
Add-Type -TypeDefinition @"
using System; using System.IO; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Security.Cryptography;
public static class Rich {
  const string D = "$dll";
  [StructLayout(LayoutKind.Sequential)] public struct BlockId { public uint pool; public ushort block; }
  [UnmanagedFunctionPointer(CallingConvention.Winapi)] delegate ushort Action(IntPtr rec, ushort type, uint len, IntPtr ctx);
  [DllImport(D)] static extern ushort NSFDbOpen(byte[] path, out uint h);
  [DllImport(D)] static extern ushort NSFDbClose(uint h);
  [DllImport(D)] static extern ushort NSFNoteOpenExt(uint db, uint id, uint flags, out uint note);
  [DllImport(D)] static extern ushort NSFNoteClose(uint note);
  [DllImport(D)] static extern ushort NSFItemInfo(uint note, IntPtr name, ushort len, out BlockId item, out ushort type, out BlockId value, out uint vlen);
  [DllImport(D)] static extern ushort NSFItemInfoNext(uint note, BlockId prev, IntPtr name, ushort len, out BlockId item, out ushort type, out BlockId value, out uint vlen);
  [DllImport(D)] static extern void NSFItemQuery(uint note, BlockId item, byte[] name, ushort size, out ushort nameLen, out ushort flags, out ushort type, out BlockId value, out uint vlen);
  [DllImport(D)] static extern ushort EnumCompositeBuffer(BlockId value, uint vlen, Action a, IntPtr ctx);
  [DllImport(D)] static extern ushort ConvertItemToText(BlockId value, uint vlen, byte[] delim, ushort perLine, out uint buf, out uint len, int stripTabs);
  [DllImport(D)] static extern IntPtr OSLockObject(uint h);
  [DllImport(D)] static extern int OSUnlockObject(uint h);
  [DllImport(D)] static extern ushort OSMemFree(uint h);
  [DllImport(D)] static extern uint OSTranslate32(ushort mode, byte[] i, uint il, byte[] o, uint ol);
  static byte[] A(string s) { return Encoding.ASCII.GetBytes(s + "\0"); }
  static string Utf(byte[] b) { // LMBCS to UTF-8 with Notes itself
    if (b.Length == 0) return "";
    var o = new byte[b.Length * 4 + 16]; uint n = OSTranslate32(22, b, (uint)b.Length, o, (uint)o.Length);
    return Encoding.UTF8.GetString(o, 0, (int)n);
  }
  public static string[] Run(string path, string[] ids) {
    var o = new List<string>(); uint db, note;
    ushort s = NSFDbOpen(A(path), out db); if (s != 0) throw new Exception("open 0x" + s.ToString("X4"));
    foreach (var id in ids) {
      s = NSFNoteOpenExt(db, Convert.ToUInt32(id, 16), 0x03000000, out note);
      if (s != 0) { o.Add(id + "\t\tERR open 0x" + s.ToString("X4")); continue; }
      BlockId item, value; ushort type; uint len;
      s = NSFItemInfo(note, IntPtr.Zero, 0, out item, out type, out value, out len);
      while (s == 0) {
        if (type == 1) {
          var nb = new byte[256]; ushort nl, fl, ty; BlockId v2; uint l2;
          NSFItemQuery(note, item, nb, 256, out nl, out fl, out ty, out v2, out l2);
          int count = 0; var list = new StringBuilder(); var ms = new MemoryStream();
          Action act = (p, t, n, c) => {
            var b = new byte[n]; Marshal.Copy(p, b, 0, (int)n); count++;
            list.Append(t.ToString("X4")).Append(':').Append(n).Append(' ');
            ms.Write(BitConverter.GetBytes(t), 0, 2); ms.Write(BitConverter.GetBytes(n), 0, 4); ms.Write(b, 0, b.Length); return 0; };
          ushort e = EnumCompositeBuffer(value, len, act, IntPtr.Zero); GC.KeepAlive(act);
          string h; using (var sha = SHA256.Create()) h = BitConverter.ToString(sha.ComputeHash(ms.ToArray())).Replace("-", "").ToLowerInvariant();
          uint buf, tl; string text = "-"; ushort c2 = ConvertItemToText(value, len, A("\n"), 60000, out buf, out tl, 0);
          if (c2 == 0 && buf != 0) { IntPtr p = OSLockObject(buf); var tb = new byte[tl]; Marshal.Copy(p, tb, 0, (int)tl); OSUnlockObject(buf); OSMemFree(buf); text = Convert.ToBase64String(Encoding.UTF8.GetBytes(Utf(tb))); }
          else if (c2 != 0) text = "ERR 0x" + c2.ToString("X4");
          o.Add(id + "\t" + Utf(nb.AsN(nl)) + "\t" + e.ToString("X4") + "\t" + count + "\t" + h + "\t" + list.ToString().Trim() + "\t" + text);
        }
        var prev = item; s = NSFItemInfoNext(note, prev, IntPtr.Zero, 0, out item, out type, out value, out len);
      }
      NSFNoteClose(note);
    }
    NSFDbClose(db); return o.ToArray();
  }
  static byte[] AsN(this byte[] b, int n) { var r = new byte[n]; Array.Copy(b, r, n); return r; }
}
"@
$ids = [string[]]@(Get-Content -LiteralPath $NoteIdFile | Where-Object { $_ })
$rows = [Rich]::Run((Resolve-Path -LiteralPath $DatabasePath).Path, $ids)
$full = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutFile)
[IO.File]::WriteAllLines($full, [string[]]$rows, (New-Object Text.UTF8Encoding $false))
"$($rows.Count) rich text items in $($ids.Count) notes"
