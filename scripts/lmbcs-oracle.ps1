param([Parameter(Mandatory = $true)][string]$OutDir, [string]$NotesDir = 'C:\HCL\Notes')

# Dumps Notes' own LMBCS mapping via nnotes.dll!OSTranslate. No database is opened.
#   encode.tsv: Unicode scalar (hex) -> LMBCS bytes as Notes would store them, and
#               the code units Notes reads back from those bytes
#   decode.tsv: raw LMBCS sequence -> code units, for every group prefix
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$OutDir = (Resolve-Path -LiteralPath $OutDir).Path
$session = New-Object -Com 'Lotus.NotesSession'
$session.Initialize()
$dll = (Join-Path $NotesDir 'nnotes.dll').Replace('\', '\\')
Add-Type -TypeDefinition @"
using System; using System.IO; using System.Text; using System.Runtime.InteropServices;
public static class Lmbcs {
  [DllImport("$dll")] static extern ushort OSTranslate(ushort mode, byte[] i, ushort il, byte[] o, ushort ol);
  static byte[] T(ushort mode, byte[] i) {
    var o = new byte[64]; int n = OSTranslate(mode, i, (ushort)i.Length, o, 64);
    var r = new byte[n]; Array.Copy(o, r, n); return r;
  }
  static string Hex(byte[] b) { return BitConverter.ToString(b).Replace("-", ""); }
  static string Units(byte[] b) {
    var s = new StringBuilder();
    for (int i = 0; i + 1 < b.Length; i += 2) { if (i > 0) s.Append(' '); s.Append((b[i] | b[i+1] << 8).ToString("X4")); }
    return s.ToString();
  }
  static void D(StreamWriter w, params byte[] seq) { w.WriteLine(Hex(seq) + "\t" + Units(T(20, seq))); }
  public static void Run(string dir) {
    using (var w = new StreamWriter(Path.Combine(dir, "encode.tsv")))
      for (int cp = 1; cp < 0x20000; cp++) {
        if (cp >= 0xD800 && cp < 0xE000) continue;
        byte[] l = T(23, Encoding.Unicode.GetBytes(char.ConvertFromUtf32(cp)));
        w.WriteLine(cp.ToString("X4") + "\t" + Hex(l) + "\t" + Units(T(20, l)));
      }
    using (var w = new StreamWriter(Path.Combine(dir, "decode.tsv"))) {
      for (int b = 0; b < 256; b++) D(w, (byte)b);
      for (int g = 1; g < 0x20; g++) for (int b = 0; b < 256; b++) D(w, (byte)g, (byte)b);
      for (int g = 0x10; g < 0x14; g++) for (int a = 0; a < 256; a++) for (int b = 0; b < 256; b++) D(w, (byte)g, (byte)a, (byte)b);
    }
  }
}
"@
[Lmbcs]::Run($OutDir)
Get-ChildItem -LiteralPath $OutDir | Select-Object Name, Length
