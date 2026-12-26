# Build from the lockfile and package only known application files, even if
# the previously unpacked application has since created a private database.
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    $platform = 'x86_64-pc-windows-msvc'
    $hostLine = rustc -vV | Select-String -Pattern '^host: '
    if ("$hostLine" -ne "host: $platform") {
        throw "Use a Rust toolchain for $platform."
    }
    # Keep local source and dependency paths out of embedded Rust diagnostics.
    $remaps = @(
        "--remap-path-prefix=$HOME=home"
        "--remap-path-prefix=$($PWD.Path)=project"
        if ($env:CARGO_HOME) { "--remap-path-prefix=$env:CARGO_HOME=cargo" }
        if ($env:RUSTUP_HOME) { "--remap-path-prefix=$env:RUSTUP_HOME=rustup" }
    )
    $flags = ConvertTo-Json -InputObject $remaps -Compress
    cargo --config "target.$platform.rustflags=$flags" build --release --locked
    if ($LASTEXITCODE) { throw 'Release build failed.' }

    $metadata = cargo metadata --locked --format-version 1 --filter-platform $platform | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'Could not read Cargo metadata.' }
    $app = $metadata.packages | Where-Object { $_.id -eq $metadata.resolve.root }
    $name = "StoreListHelper-$($app.version)-windows-x64"
    $folder = New-Item -ItemType Directory -Force -Path "dist/$name"
    $exe = Join-Path $metadata.target_directory 'release/StoreListHelper.exe'
    Copy-Item -LiteralPath $exe, 'LICENSE', 'README.md' -Destination $folder.FullName
    $docs = New-Item -ItemType Directory -Force -Path (Join-Path $folder.FullName 'docs')
    $guideFiles = 'docs/guide.md', 'docs/order-sheet.jpg', 'docs/print-preview.jpg'
    Copy-Item -LiteralPath $guideFiles -Destination $docs.FullName

    # Preserve the notices supplied with the resolved crates and embedded fonts.
    $notices = foreach ($package in $metadata.packages | Sort-Object name, version) {
        if ($package.id -eq $app.id) { continue }
        $source = Split-Path -Parent $package.manifest_path
        "=== $($package.name) $($package.version)    $($package.license) ==="
        $package.repository
        $files = Get-ChildItem -LiteralPath $source -File | Where-Object {
            $_.Name -match '^(LICENSE|LICENCE|COPYING|NOTICE|COPYRIGHT)'
        }
        if ($package.name -eq 'epaint_default_fonts') {
            $files = Get-ChildItem -LiteralPath (Join-Path $source 'fonts') -Filter '*.txt' -File
        }
        foreach ($file in $files) {
            Get-Content -LiteralPath $file.FullName -Raw -Encoding utf8
        }
        ''
    }
    $notices | Set-Content -LiteralPath (Join-Path $folder.FullName 'ThirdPartyNotices.txt') -Encoding utf8

    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = Join-Path $folder.Parent.FullName "$name.zip"
    $stream = [IO.File]::Create($archive)
    try {
        $zip = [IO.Compression.ZipArchive]::new($stream, [IO.Compression.ZipArchiveMode]::Create)
        try {
            $files = 'StoreListHelper.exe', 'README.md', 'LICENSE', 'ThirdPartyNotices.txt'
            foreach ($file in $files + $guideFiles) {
                $path = Join-Path $folder.FullName $file
                [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $path, "$name/$file")
            }
        } finally { $zip.Dispose() }
    } finally { $stream.Dispose() }
    Write-Output $archive
} finally { Pop-Location }
