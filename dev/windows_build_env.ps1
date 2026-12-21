# Dot-source on a Windows runner before cargo: the vendored OpenSSL then
# builds with jom, a parallel stand-in for nmake, instead of one file at a
# time. openssl-src asks the cc crate for "nmake.exe"; inside a Visual Studio
# developer environment cc takes the first one on PATH, so jom is put there
# under that name. jom only runs the build: nothing of it ends up in the
# binaries, and the checksum below is what vouches for it.
#
# The caller's step must fail on the first failing command, as Bash does:
# this needs PowerShell 7.4 and the preference set here by dot-sourcing.
$ErrorActionPreference = 'Stop'
if ($PSVersionTable.PSVersion -lt [version]'7.4') { throw 'PowerShell 7.4 or later is needed' }
$PSNativeCommandUseErrorActionPreference = $true

$version = '1_1_7'
$sha256 = '4c8af345586a9a08fbfd2f613fcac748226d91a75627aa3581b297dd513046fe'
$tools = Join-Path $env:RUNNER_TEMP 'jom'
New-Item -ItemType Directory -Force $tools | Out-Null
$zip = Join-Path $tools 'jom.zip'
Invoke-WebRequest "https://download.qt.io/official_releases/jom/jom_$version.zip" -OutFile $zip `
    -MaximumRetryCount 3 -RetryIntervalSec 5
if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne $sha256) { throw 'jom checksum mismatch' }
Expand-Archive $zip (Join-Path $tools 'unpacked') -Force
$shim = Join-Path $tools 'bin'
New-Item -ItemType Directory -Force $shim | Out-Null
Copy-Item (Join-Path $tools 'unpacked\jom.exe') (Join-Path $shim 'nmake.exe') -Force

$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$vs = & $vswhere -latest -products * `
    -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (-not $vs) { throw 'no Visual Studio C++ tools' }
$vcvars = Join-Path $vs 'VC\Auxiliary\Build\vcvars64.bat'
foreach ($line in cmd /c "`"$vcvars`" >nul && set") {
    $name, $value = $line -split '=', 2
    if ($name -and $null -ne $value) { Set-Item "env:$name" $value }
}
if (-not $env:VCINSTALLDIR) { throw 'the Visual Studio environment did not load' }

# Native Perl for OpenSSL's Configure, then the stand-in ahead of nmake.
$env:PATH = "$shim;$(Split-Path $env:OPENSSL_SRC_PERL);$env:PATH"
# Parallel compiles share one .pdb file.
$env:CL = '/FS'

# cc now takes every tool from PATH. A wrong one must stop the build here,
# not fall back to nmake or to another program called link.exe.
if ($env:VSCMD_ARG_TGT_ARCH -ne 'x64') { throw 'not an x64 developer environment' }
if ((Get-Command nmake.exe).Source -ne (Join-Path $shim 'nmake.exe')) { throw 'nmake.exe is not jom' }
foreach ($tool in 'cl.exe', 'link.exe', 'lib.exe') {
    $found = (Get-Command $tool).Source
    if (-not $found.StartsWith($env:VCToolsInstallDir, 'OrdinalIgnoreCase')) {
        throw "$tool resolves to $found"
    }
}
nmake.exe /VERSION
