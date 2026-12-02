<# Install dtui from GitHub Releases (Windows PowerShell).

One-liner:
  curl -L https://raw.githubusercontent.com/liyu1981/disktree-tui/main/scripts/install.ps1 | powershell -noprofile -ExecutionPolicy Bypass -c -

Requires: PowerShell 5.1+ (or 7+) and internet access.
#>

param(
  [string]$Repo = $env:DTUI_REPO ?? "liyu1981/disktree-tui",
  [string]$Tag  = $env:DTUI_TAG ?? "latest",
  [string]$InstallDir = $env:DTUI_INSTALL_DIR ?? (Join-Path $env:USERPROFILE ".local\bin")
)

$ErrorActionPreference = "Stop"

$arch = if ([Environment]::Is64BitProcess) { "x86_64" } else { throw "Unsupported architecture" }
$platform = "pc-windows-msvc"
$asset = "dtui-${Tag}-${arch}-${platform}.zip"
$url = "https://github.com/${Repo}/releases/download/${Tag}/${asset}"

$tmpDir = Join-Path $env:TEMP ("dtui-install-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $tmpDir -Force | Out-Null
try {
  Write-Host "Downloading ${url} ..."
  Invoke-WebRequest -Uri $url -OutFile (Join-Path $tmpDir $asset)

  Write-Host "Extracting ..."
  Expand-Archive -Path (Join-Path $tmpDir $asset) -DestinationPath $tmpDir -Force

  $binName = "dtui.exe"
  $found = Get-ChildItem -Path $tmpDir -Recurse -File -Filter $binName | Select-Object -First 1
  if (-not $found) {
    throw "Binary '${binName}' not found in archive."
  }

  New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
  $dest = Join-Path $InstallDir $binName
  Copy-Item -Path $found.FullName -Destination $dest -Force

  Write-Host "Installed ${binName} to ${dest}"
  Write-Host "Make sure ${InstallDir} is on your PATH."
} finally {
  Remove-Item -Path $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
}
