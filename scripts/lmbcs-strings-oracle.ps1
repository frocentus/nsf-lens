param([Parameter(Mandatory = $true)][string]$OutFile, [int]$Count = 60000, [switch]$Pairs, [string]$NotesDir = 'C:\HCL\Notes')

# Encodes random mixed strings with Notes (nnotes.dll!OSTranslate) and writes
# "UTF-16 code units (hex) TAB LMBCS bytes (hex)". With -Pairs it instead encodes
# every BMP character after one character of each group and writes only results
# that differ from the character on its own: "group, character, bytes".
# No database is opened.
$ErrorActionPreference = 'Stop'
$session = New-Object -Com 'Lotus.NotesSession'
$session.Initialize()
$dll = (Join-Path $NotesDir 'nnotes.dll').Replace('\', '\\')
Add-Type -TypeDefinition @"
using System; using System.IO; using System.Text; using System.Runtime.InteropServices;
public static class LmbcsStrings {
  [DllImport("$dll")] static extern ushort OSTranslate(ushort mode, byte[] i, ushort il, byte[] o, ushort ol);
  static readonly int[][] R = { new[]{0x20,0x7F}, new[]{0x80,0x100}, new[]{0x100,0x250}, new[]{0x370,0x530}, new[]{0x590,0x700},
    new[]{0xE00,0xE60}, new[]{0x2000,0x2400}, new[]{0x3000,0x3100}, new[]{0x4E00,0x9FA0}, new[]{0xAC00,0xD7A0}, new[]{0xE000,0xFFFE}, new[]{0x1F300,0x1F700}, new[]{1,0x20} };
  static string Enc(string t, byte[] o) {
    var u = Encoding.Unicode.GetBytes(t); int l = OSTranslate(23, u, (ushort)u.Length, o, 4096);
    return BitConverter.ToString(o, 0, l).Replace("-", "");
  }
  public static int Pairs(string file) {
    var o = new byte[4096]; int n = 0; // one character of each group, by Notes' own choice
    string first = "\u0126\u0391\u05D0\u0628\u0411\u0104\u011E\u0E01\u3042\uAC01\u02C9\u4E02\u00E4";
    using (var w = new StreamWriter(file)) foreach (char f in first) {
      string p = Enc(f.ToString(), o); w.WriteLine("#\t" + ((int)f).ToString("X4") + "\t" + p);
      for (int c = 1; c < 0x10000; c++) {
        if (c >= 0xD800 && c < 0xE000) continue;
        string a = Enc(((char)c).ToString(), o), b = Enc(f.ToString() + (char)c, o);
        if (b != p + a) { w.WriteLine(p.Substring(0, 2) + "\t" + c.ToString("X4") + "\t" + (b.StartsWith(p) ? b.Substring(p.Length) : "?" + b)); n++; }
      }
    }
    return n;
  }
  public static void Run(string file, int count) {
    var rnd = new Random(42); var o = new byte[4096];
    using (var w = new StreamWriter(file)) for (int k = 0; k < count; k++) {
      var s = new StringBuilder(); int n = rnd.Next(1, 24); int[] r = R[rnd.Next(R.Length)];
      for (int i = 0; i < n; i++) {
        if (rnd.Next(3) == 0) r = R[rnd.Next(R.Length)];
        s.Append(char.ConvertFromUtf32(rnd.Next(r[0], r[1])));
      }
      var u = Encoding.Unicode.GetBytes(s.ToString()); int l = OSTranslate(23, u, (ushort)u.Length, o, 4096);
      var h = new StringBuilder(); for (int i = 0; i < u.Length; i += 2) h.Append((u[i] | u[i+1] << 8).ToString("X4"));
      w.WriteLine(h + "\t" + BitConverter.ToString(o, 0, l).Replace("-", ""));
    }
  }
}
"@
$full = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutFile)
if ($Pairs) { "$([LmbcsStrings]::Pairs($full)) differing pairs"; return }
[LmbcsStrings]::Run($full, $Count)
"$Count strings"
