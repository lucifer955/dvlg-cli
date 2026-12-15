# Install dvlg on Windows (PowerShell):
#
#   irm https://raw.githubusercontent.com/lucifer955/dvlg-cli/main/install.ps1 | iex
#
# Options (environment variables):
#   $env:DVLG_VERSION = "v0.3.0"        install a specific release instead of the latest
#   $env:DVLG_INSTALL_DIR = "C:\tools"  install somewhere else
#                                       (default: %LOCALAPPDATA%\Programs\dvlg, no admin needed)

function Install-Dvlg {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'  # much faster downloads on Windows PowerShell 5

    $Repo = 'lucifer955/dvlg-cli'
    $Version = if ($env:DVLG_VERSION) { $env:DVLG_VERSION } else { 'latest' }
    $BaseUrl = if ($env:DVLG_BASE_URL) {
        $env:DVLG_BASE_URL
    } elseif ($Version -eq 'latest') {
        "https://github.com/$Repo/releases/latest/download"
    } else {
        "https://github.com/$Repo/releases/download/$Version"
    }

    # x64 binaries also run on Windows on ARM through emulation.
    if (-not [Environment]::Is64BitOperatingSystem) {
        throw 'dvlg install: a 64-bit Windows is required.'
    }
    $Asset = 'dvlg-x86_64-windows.zip'

    $Dir = if ($env:DVLG_INSTALL_DIR) {
        $env:DVLG_INSTALL_DIR
    } else {
        Join-Path $env:LOCALAPPDATA 'Programs\dvlg'
    }

    function Get-File($Url, $OutFile) {
        if ($Url -match '^https?://') {
            [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
            Invoke-WebRequest -UseBasicParsing -Uri $Url -OutFile $OutFile
        } else {
            Copy-Item -Path $Url -Destination $OutFile  # local folder, used for testing
        }
    }

    $Tmp = Join-Path ([IO.Path]::GetTempPath()) ("dvlg-install-" + [guid]::NewGuid())
    New-Item -ItemType Directory -Path $Tmp | Out-Null
    try {
        Write-Host "Downloading $Asset ($Version)..."
        $Zip = Join-Path $Tmp $Asset
        Get-File "$BaseUrl/$Asset" $Zip
        Get-File "$BaseUrl/$Asset.sha256" "$Zip.sha256"

        $Expected = ((Get-Content "$Zip.sha256" -Raw).Trim() -split '\s+')[0].ToLower()
        $Actual = (Get-FileHash $Zip -Algorithm SHA256).Hash.ToLower()
        if ($Expected -ne $Actual) {
            throw 'dvlg install: checksum mismatch; not installing.'
        }

        Expand-Archive -Path $Zip -DestinationPath $Tmp -Force
        New-Item -ItemType Directory -Path $Dir -Force | Out-Null
        Copy-Item -Path (Join-Path $Tmp 'dvlg.exe') -Destination $Dir -Force
    } finally {
        Remove-Item -Recurse -Force $Tmp -ErrorAction SilentlyContinue
    }

    $Exe = Join-Path $Dir 'dvlg.exe'
    Write-Host "Installed $(& $Exe --version) to $Exe"

    # Add the folder to the user's PATH (no admin needed).
    $UserPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    $Entries = if ($UserPath) { $UserPath -split ';' } else { @() }
    if ($Entries -notcontains $Dir) {
        $NewPath = (@($Entries | Where-Object { $_ }) + $Dir) -join ';'
        [Environment]::SetEnvironmentVariable('Path', $NewPath, 'User')
        Write-Host "Added $Dir to your PATH. Open a new terminal to use 'dvlg' everywhere."
    }
    if (($env:Path -split ';') -notcontains $Dir) {
        $env:Path = "$env:Path;$Dir"
    }

    if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
        Write-Host 'Note: dvlg needs git: winget install Git.Git'
    }
    if (-not (Get-Command gh -ErrorAction SilentlyContinue)) {
        Write-Host 'Note: to sync with GitHub, install gh: winget install GitHub.cli'
    }

    Write-Host ''
    Write-Host "Next: run 'dvlg setup'"
}

Install-Dvlg
