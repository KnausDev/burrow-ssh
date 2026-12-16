# Builds the package for the Microsoft Store: target\package\BurrowSSH_<version>_x64.msix.
# With -Install it registers the same files for the current user instead, to
# try them out. That needs Developer Mode, because only the Store signs.
#Requires -Version 7
param([switch]$Install)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

$root = Split-Path $PSScriptRoot
# An installed package keeps its files in use, so it gets a folder of its own.
$layout = Join-Path $root ($Install ? 'target\package\installed' : 'target\package\layout')
$sdk = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" |
    Sort-Object FullName -Descending | Select-Object -First 1 | Split-Path
if (-not $sdk) { throw 'Install the Windows SDK, it has makeappx and makepri.' }

# The Store wants four numbers, and the last one 0.
$version = (cargo metadata --no-deps --format-version 1 --manifest-path (Join-Path $root 'Cargo.toml') |
    ConvertFrom-Json).packages | Where-Object name -EQ 'ssh-tunnel-manager' | ForEach-Object version
$version = "$version.0"

cargo build --release --workspace --manifest-path (Join-Path $root 'Cargo.toml')

$name = 'KnausDev.BurrowSSH'
if ($Install) {
    # Files of a registered package are in use until it is removed.
    Get-AppxPackage $name | Remove-AppxPackage
    Get-Process ssh-tunnel-manager, ssh-tunnel-manager-command-palette -ErrorAction Ignore |
        Where-Object Path -Like "$layout\*" | Wait-Process -Timeout 10
}
if (Test-Path $layout) { Remove-Item $layout -Recurse -Force }
New-Item $layout -ItemType Directory | Out-Null
Copy-Item (Join-Path $root 'target\release\ssh-tunnel-manager.exe') $layout
Copy-Item (Join-Path $root 'target\release\ssh-tunnel-manager-command-palette.exe') $layout
# Windows needs it to pass the extension's objects to Command Palette.
Copy-Item (Join-Path $root 'command-palette\metadata\*.winmd') $layout
Copy-Item (Join-Path $PSScriptRoot 'Public') $layout -Recurse
Copy-Item (Join-Path $PSScriptRoot 'Assets') $layout -Recurse
# The pictures that the extension shows in Command Palette.
Get-ChildItem (Join-Path $root 'command-palette\package\Assets') -Exclude 'logo-*' |
    Copy-Item -Destination (Join-Path $layout 'Assets')
(Get-Content (Join-Path $PSScriptRoot 'AppxManifest.xml') -Raw) -replace 'Version="0\.0\.0\.0"', "Version=`"$version`"" |
    Set-Content (Join-Path $layout 'AppxManifest.xml') -NoNewline

# Lets Windows pick the picture of the right size.
$config = Join-Path $root 'target\package\priconfig.xml'
& "$sdk\makepri.exe" createconfig /cf $config /dq en-US /pv 10.0.0 /o | Out-Null
& "$sdk\makepri.exe" new /pr $layout /cf $config /mn (Join-Path $layout 'AppxManifest.xml') /of (Join-Path $layout 'resources.pri') /o | Out-Null

if ($Install) {
    # Its extension would show up twice in Command Palette.
    Get-AppxPackage KnausDev.SshTunnelManager.CommandPalette | Remove-AppxPackage
    Add-AppxPackage -Register (Join-Path $layout 'AppxManifest.xml')
    Write-Host 'Installed. In Command Palette, run "Reload Command Palette extensions".'
    return
}
$msix = Join-Path $root "target\package\BurrowSSH_${version}_x64.msix"
& "$sdk\makeappx.exe" pack /d $layout /p $msix /o | Out-Null
Write-Host "Built $msix. Upload it in Partner Center, under Packages."
