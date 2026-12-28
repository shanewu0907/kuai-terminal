[CmdletBinding(DefaultParameterSetName = 'Download')]
param(
    [Parameter(ParameterSetName = 'Download')]
    [ValidatePattern('^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-(alpha|beta)\.(0|[1-9][0-9]*))?$')]
    [string]$Version,

    [Parameter(Mandatory, ParameterSetName = 'Local')]
    [string]$Archive,

    [Parameter(Mandatory, ParameterSetName = 'Local')]
    [string]$ChecksumFile
)

$ErrorActionPreference = 'Stop'
$release = 'https://github.com/shanewu0907/kuai-terminal/releases'
$system = [Environment]::SystemDirectory
$curl = Join-Path $system 'curl.exe'
$tar = Join-Path $system 'tar.exe'

function Get-ReleaseFile([string]$Url, [string]$Destination, [long]$Limit) {
    & $curl -q --fail --silent --show-error --location --max-redirs 5 --proto '=https' --proto-redir '=https' --connect-timeout 10 --max-time 180 --max-filesize $Limit --output $Destination -- $Url
    if ($LASTEXITCODE -ne 0 -or (Get-Item -LiteralPath $Destination).Length -gt $Limit) {
        throw 'Could not download the release file.'
    }
}

function Assert-RegularItem([string]$Path, [bool]$Directory) {
    $item = Get-Item -LiteralPath $Path -Force
    if (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $item.PSIsContainer -ne $Directory) {
        throw "Unexpected file type at $Path."
    }
}

function Assert-WindowsBinary([string]$Path, [int]$Machine) {
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($Path))
    try {
        if ($reader.ReadUInt16() -ne 0x5a4d) { throw 'Invalid executable.' }
        $reader.BaseStream.Position = 60
        $reader.BaseStream.Position = $reader.ReadUInt32()
        if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne $Machine) {
            throw 'The executable does not match this processor.'
        }
    } finally {
        $reader.Dispose()
    }
}

$processor = $env:PROCESSOR_ARCHITECTURE
if ($env:PROCESSOR_ARCHITEW6432) { $processor = $env:PROCESSOR_ARCHITEW6432 }
if ($PSVersionTable.PSEdition -eq 'Core') {
    $processor = [Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()
}
switch -Regex ($processor) {
    '^(AMD64|X64)$' { $platform = 'windows-x86_64'; $machine = 0x8664; break }
    '^ARM64$' { $platform = 'windows-arm64'; $machine = 0xaa64; break }
    default { throw "Unsupported processor: $processor." }
}

if (-not $env:LOCALAPPDATA -or -not [IO.Path]::IsPathRooted($env:LOCALAPPDATA)) {
    throw 'LOCALAPPDATA must point to the local user data directory.'
}
$programs = Join-Path $env:LOCALAPPDATA 'Programs'
$folder = Join-Path $programs 'kuai'
$dest = Join-Path $folder 'kuai.exe'
if ((Get-Item -LiteralPath $dest -Force -ErrorAction SilentlyContinue) -or
    (Get-Command kuai -ErrorAction SilentlyContinue)) {
    throw 'A kuai installation already exists. Use kuai update or its package manager.'
}

$stage = Join-Path ([IO.Path]::GetTempPath()) ('kuai-' + [Guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($stage)
$oldTarOptions = $env:TAR_OPTIONS
$env:TAR_OPTIONS = $null
try {
    $sums = Join-Path $stage 'SHA256SUMS'
    if ($PSCmdlet.ParameterSetName -eq 'Local') {
        Copy-Item -LiteralPath $ChecksumFile -Destination $sums
    } else {
        $route = if ($Version) { "download/v$Version" } else { 'latest/download' }
        Get-ReleaseFile "$release/$route/SHA256SUMS" $sums 4194304
    }
    if ((Get-Item -LiteralPath $sums).Length -gt 4194304) { throw 'Checksum file is too large.' }

    $versionPattern = '[0-9]+\.[0-9]+\.[0-9]+'
    if ($PSCmdlet.ParameterSetName -eq 'Local' -or $Version) {
        $versionPattern += '(-(alpha|beta)\.[0-9]+)?'
    }
    $pattern = "^(?<hash>[0-9a-fA-F]{64})\s+\*?(?<name>kuai-terminal-(?<version>$versionPattern)-$platform\.tar\.gz)$"
    $records = @(
        foreach ($line in Get-Content -LiteralPath $sums) {
            if ($line -cmatch $pattern) {
                $match = @{ Name = $Matches.name; Version = $Matches.version; Hash = $Matches.hash }
                if (($PSCmdlet.ParameterSetName -eq 'Local' -and [IO.Path]::GetFileName($Archive) -ceq $match.Name) -or
                    ($PSCmdlet.ParameterSetName -eq 'Download' -and (-not $Version -or $match.Version -ceq $Version))) {
                    $match
                }
            }
        }
    )
    if ($records.Count -ne 1) { throw "Expected one checksum for $platform." }
    $selected = $records[0]
    $bundle = Join-Path $stage $selected.Name
    if ($PSCmdlet.ParameterSetName -eq 'Local') {
        if ((Get-Item -LiteralPath $Archive).Length -gt 268435456) { throw 'Archive is too large.' }
        Copy-Item -LiteralPath $Archive -Destination $bundle
    } else {
        Get-ReleaseFile "$release/download/v$($selected.Version)/$($selected.Name)" $bundle 268435456
    }
    if ((Get-FileHash -Algorithm SHA256 -LiteralPath $bundle).Hash -ine $selected.Hash) {
        throw 'Release archive checksum failed.'
    }
    $directory = $selected.Name -replace '\.tar\.gz$'
    $member = "$directory/kuai.exe"
    $listing = @(& $tar -tvzf $bundle -- $member)
    if ($LASTEXITCODE -ne 0 -or $listing.Count -ne 1 -or
        -not $listing[0].StartsWith('-') -or -not $listing[0].EndsWith(" $member")) {
        throw 'The archive must contain exactly one regular kuai.exe.'
    }
    & $tar -xzf $bundle -C $stage -- $member
    if ($LASTEXITCODE -ne 0) { throw 'Could not extract the release archive.' }
    $binary = Join-Path $stage $member
    Assert-RegularItem (Join-Path $stage $directory) $true
    Assert-RegularItem $binary $false
    Assert-WindowsBinary $binary $machine

    # Stage on the destination volume, then move without overwriting.
    foreach ($path in @($env:LOCALAPPDATA, $programs, $folder)) {
        if (-not (Test-Path -LiteralPath $path)) { [void][IO.Directory]::CreateDirectory($path) }
        Assert-RegularItem $path $true
    }
    $pending = Join-Path $folder ('.kuai-' + [Guid]::NewGuid().ToString('N'))
    try {
        [IO.File]::Copy($binary, $pending, $false)
        [IO.File]::Move($pending, $dest)
    } finally {
        if ([IO.File]::Exists($pending)) { [IO.File]::Delete($pending) }
    }
} finally {
    $env:TAR_OPTIONS = $oldTarOptions
    if ([IO.Directory]::Exists($stage)) { [IO.Directory]::Delete($stage, $true) }
}

if (($env:Path -split ';') -inotcontains $folder) { $env:Path = "$folder;$env:Path" }
Write-Output "Installed $dest"
Write-Output 'Run kuai in this session, or use the full path from a new shell.'
