# Compile Fate On et pose « Fate On.exe » (logo et nom compris) à la racine du projet.
# -Essai : le laisse dans target\essai, sans toucher à celui qui sert.
param([switch]$Essai)
$ErrorActionPreference = 'Stop'
$r = $PSScriptRoot
# Un Rust propre au projet s'il existe dans outils, sinon celui du PC.
$cargo = 'cargo'
if (Test-Path "$r\outils\cargo\bin\cargo.exe") { $env:CARGO_HOME = "$r\outils\cargo"; $env:RUSTUP_HOME = "$r\outils\rustup"; $cargo = "$r\outils\cargo\bin\cargo.exe" }
# Sans cela, Rust écrirait dans l'exe les chemins du PC qui compile.
$env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$r=." + [char]0x1f + "--remap-path-prefix=$env:USERPROFILE=~"
$ErrorActionPreference = 'Continue'
& $cargo build --release --manifest-path "$r\Cargo.toml" --target-dir "$r\target\essai" --message-format short
if ($LASTEXITCODE -ne 0) { exit 1 }
$ErrorActionPreference = 'Stop'
Add-Type @'
using System; using System.IO; using System.Text; using System.Runtime.InteropServices;
public class Ressources {
  [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)] static extern IntPtr BeginUpdateResource(string f, bool d);
  [DllImport("kernel32.dll",SetLastError=true)] static extern bool UpdateResource(IntPtr h, IntPtr t, IntPtr n, ushort l, byte[] d, int s);
  [DllImport("kernel32.dll",SetLastError=true)] static extern bool EndUpdateResource(IntPtr h, bool d);
  static byte[] Noeud(string cle, byte[] val, int lval, ushort type, params byte[][] fils) {
    var m = new MemoryStream(); var w = new BinaryWriter(m);
    w.Write((ushort)0); w.Write((ushort)lval); w.Write(type); w.Write(Encoding.Unicode.GetBytes(cle + "\0"));
    while (m.Length % 4 != 0) w.Write((byte)0);
    w.Write(val);
    foreach (var f in fils) { while (m.Length % 4 != 0) w.Write((byte)0); w.Write(f); }
    var b = m.ToArray(); b[0] = (byte)b.Length; b[1] = (byte)(b.Length >> 8); return b;
  }
  static byte[] T(string c, string v) { return Noeud(c, Encoding.Unicode.GetBytes(v + "\0"), v.Length + 1, 1); }
  static void Poser(IntPtr h, int t, int n, byte[] d) { if (!UpdateResource(h, (IntPtr)t, (IntPtr)n, 0, d, d.Length)) throw new System.ComponentModel.Win32Exception(); }
  public static void Habiller(string exe, string ico, string nom, string ver) {
    var b = File.ReadAllBytes(ico); int n = BitConverter.ToUInt16(b, 4);
    var h = BeginUpdateResource(exe, false); if (h == IntPtr.Zero) throw new System.ComponentModel.Win32Exception();
    var g = new MemoryStream(); g.Write(b, 0, 6);
    for (int i = 0; i < n; i++) {
      int e = 6 + 16 * i, s = BitConverter.ToInt32(b, e + 8), o = BitConverter.ToInt32(b, e + 12);
      var d = new byte[s]; Array.Copy(b, o, d, 0, s); Poser(h, 3, i + 1, d);
      g.Write(b, e, 12); g.WriteByte((byte)(i + 1)); g.WriteByte(0);
    }
    Poser(h, 14, 1, g.ToArray());
    var fixe = new byte[52]; Action<int, uint> f = (i, v) => BitConverter.GetBytes(v).CopyTo(fixe, i);
    f(0, 0xFEEF04BD); f(4, 0x10000); var p = Array.ConvertAll(ver.Split((char)46), uint.Parse); f(8, p[0] << 16 | p[1]); f(12, p[2] << 16); f(16, p[0] << 16 | p[1]); f(20, p[2] << 16); f(24, 0x3F); f(32, 0x40004); f(36, 1);
    Poser(h, 16, 1, Noeud("VS_VERSION_INFO", fixe, 52, 0,
      Noeud("StringFileInfo", new byte[0], 0, 1, Noeud("040904b0", new byte[0], 0, 1, T("FileDescription", nom), T("ProductName", nom), T("FileVersion", ver), T("ProductVersion", ver))),
      Noeud("VarFileInfo", new byte[0], 0, 1, Noeud("Translation", new byte[] { 9, 4, 0xB0, 4 }, 4, 0))));
    if (!EndUpdateResource(h, false)) throw new System.ComponentModel.Win32Exception();
  }
}
'@
$version = [regex]::Match((Get-Content "$r\Cargo.toml" -Raw), '(?m)^version = "(.+?)"').Groups[1].Value
$neuf = "$r\target\essai\Fate On.exe"
Copy-Item "$r\target\essai\release\fate-on.exe" $neuf -Force
[Ressources]::Habiller($neuf, "$r\assets\fate.ico", 'Fate On', $version)
if (-not $Essai) { Copy-Item $neuf "$r\Fate On.exe" -Force; $neuf = "$r\Fate On.exe" }
"pret : $neuf"
