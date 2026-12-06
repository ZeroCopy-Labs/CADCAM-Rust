#Requires -Version 7.2
$ErrorActionPreference = 'Stop'
$target = 'x86_64-pc-windows-gnu'
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
$targetDirectory = Join-Path $root 'build\cargo'
Push-Location $root
try {
    & cargo build -p cadcam-machine-code --release --target $target --target-dir $targetDirectory
    if ($LASTEXITCODE -ne 0) { throw '机器码工具构建失败。' }
    $source = Join-Path $targetDirectory "$target\release\cadcam-machine-code.exe"
    $destination = Join-Path $root 'build\机器码工具.exe'
    Copy-Item -LiteralPath $source -Destination $destination -Force
    Write-Host "机器码工具已生成：$destination"
} finally { Pop-Location }
