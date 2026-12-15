#Requires -Version 7.2
[CmdletBinding()]
param([Parameter(Mandatory)][string]$JobFile)

$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
$jobDirectory = Split-Path -Parent ([IO.Path]::GetFullPath($JobFile))
$env:RUSTUP_TOOLCHAIN = '1.99.1-x86_64-pc-windows-gnu'
Add-Type -Path (Join-Path $PSScriptRoot '..\licensing\IssuerCrypto.cs')
Add-Type -AssemblyName System.IO.Compression.FileSystem

function Write-Json([string]$Path, $Value) {
    [IO.File]::WriteAllText($Path, ($Value | ConvertTo-Json -Depth 12), [Text.UTF8Encoding]::new($false))
}
function Assert-Inputs($Job) {
    if ((Get-FileHash -LiteralPath (Join-Path $jobDirectory 'release.cadcam-branding') -Algorithm SHA256).Hash -cne $Job.branding_sha256) {
        throw '签名发行文件发生变化，请重新打包。'
    }
    foreach ($file in @('resource/product.json', 'resource/license-public.pem', 'resource/G.ico', 'Cargo.lock')) {
        if ($file -eq 'Cargo.lock' -and -not $Job.inputs.ContainsKey($file)) { continue }
        if ((Get-FileHash -LiteralPath (Join-Path $root $file) -Algorithm SHA256).Hash -cne $Job.inputs[$file]) {
            throw "构建输入发生变化：$file。请停止其他修改后重新打包。"
        }
    }
    if ($Job.license_sha256 -and
        (Get-FileHash -LiteralPath (Join-Path $jobDirectory 'license.cadcam-license') -Algorithm SHA256).Hash -cne $Job.license_sha256) {
        throw '本机许可证在打包过程中发生变化。'
    }
}
function New-ChildPath([string]$Parent, [string]$Name) {
    $parentPath = [IO.Path]::GetFullPath($Parent)
    $child = [IO.Path]::GetFullPath((Join-Path $parentPath $Name))
    $prefix = $parentPath.TrimEnd([IO.Path]::DirectorySeparatorChar, [IO.Path]::AltDirectorySeparatorChar) + [IO.Path]::DirectorySeparatorChar
    if (-not $child.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase)) { throw '输出路径越过所选目录。' }
    return $child
}

function Copy-Runtime([string]$Executable, [string]$Destination, [string]$GccPath) {
    $objdump = (Get-Command objdump -ErrorAction Stop).Source
    $systemDirectory = [Environment]::SystemDirectory
    $queue = [Collections.Generic.Queue[string]]::new(); $queue.Enqueue($Executable)
    $seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
    $files = [Collections.Generic.List[object]]::new()
    while ($queue.Count) {
        $file = $queue.Dequeue()
        $imports = @(& $objdump -p $file)
        if ($LASTEXITCODE -ne 0) { throw "无法检查 PE 运行依赖：$file" }
        if (-not ($imports -match 'file format pei-x86-64')) { throw "不是 Windows x64 PE 文件：$file" }
        foreach ($line in $imports) {
            if ($line -notmatch 'DLL Name:\s*(\S+)') { continue }
            $name = $Matches[1]
            if ([IO.Path]::GetFileName($name) -cne $name -or $name -notmatch '^[a-zA-Z0-9_.+-]+\.dll$') { throw 'PE 导入名称无效。' }
            if (-not $seen.Add($name)) { continue }
            if ($name -match '^(api-ms-win-|ext-ms-)' -or (Test-Path -LiteralPath (Join-Path $systemDirectory $name))) {
                $files.Add([ordered]@{ name = $name; supplied_by = 'Windows' }); continue
            }
            $source = Join-Path (Split-Path -Parent $file) $name
            if (-not (Test-Path -LiteralPath $source)) { $source = Join-Path (Split-Path -Parent $GccPath) $name }
            if (-not (Test-Path -LiteralPath $source)) {
                $source = (& $GccPath "-print-file-name=$name").Trim()
                if ($LASTEXITCODE -ne 0 -or -not [IO.Path]::IsPathFullyQualified($source) -or -not (Test-Path -LiteralPath $source)) {
                    throw "找不到运行依赖 $name，请检查 GNU 运行库。不会生成缺少依赖的客户包。"
                }
            }
            Copy-Item -LiteralPath $source -Destination (Join-Path $Destination $name)
            $queue.Enqueue($source)
            $files.Add([ordered]@{ name = $name; supplied_by = 'package'; sha256 = (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash })
        }
    }
    return $files.ToArray()
}

Push-Location $root
try {
    $job = Get-Content -LiteralPath $JobFile -Raw -Encoding utf8 | ConvertFrom-Json -AsHashtable
    if ($job.schema -ne 1 -or -not $job.output) { throw '发行任务格式无效。' }
    Assert-Inputs $job
    $brandingPath = Join-Path $jobDirectory 'release.cadcam-branding'
    if ((Get-Item -LiteralPath $brandingPath).Length -gt 65536) { throw '签名发行文件过大。' }
    $envelope = Get-Content -LiteralPath $brandingPath -Raw -Encoding utf8 | ConvertFrom-Json
    $payloadBytes = [Convert]::FromBase64String($envelope.payload)
    if ($payloadBytes.Length -gt 32768) { throw '发行载荷过大。' }
    $public = [IO.File]::ReadAllText((Join-Path $root 'resource\license-public.pem'))
    if (-not [IssuerCrypto]::Verify($public, $payloadBytes, $envelope.signature)) { throw '发行资料签名无效或公钥不匹配。' }
    $payload = [Text.Encoding]::UTF8.GetString($payloadBytes) | ConvertFrom-Json
    if ($payload.schema -ne 1 -or $payload.purpose -cne 'CADCAM-Rust/branding/v1' -or $payload.product_id -cne 'CADCAM-Rust' -or $payload.issued_at -le 0) {
        throw '签名发行资料不属于本产品。'
    }
    $product = Get-Content -LiteralPath (Join-Path $root 'resource\product.json') -Raw -Encoding utf8 | ConvertFrom-Json
    foreach ($field in @('name', 'publisher', 'contact', 'website', 'description', 'notes')) {
        if ($payload.product.$field -cne $product.$field) { throw '签名发行资料与构建资料不一致。' }
    }
    $activation = '首开后复制本机机器码发给发行方，再导入收到的许可证。'
    $licensePath = $null
    if ($job.license_sha256) {
        $licensePath = Join-Path $jobDirectory 'license.cadcam-license'
        if ((Get-Item -LiteralPath $licensePath).Length -gt 65536) { throw '许可证文件过大。' }
        $license = [IO.File]::ReadAllText($licensePath) | ConvertFrom-Json
        $claimsBytes = [Convert]::FromBase64String($license.payload)
        if (-not [IssuerCrypto]::Verify($public, $claimsBytes, $license.signature)) { throw '客户包许可证验签失败。' }
        $claims = [Text.Encoding]::UTF8.GetString($claimsBytes) | ConvertFrom-Json
        if ($claims.schema -ne 2 -or $claims.purpose -cne 'CADCAM-Rust/offline-license/v2' -or
            $claims.product_id -cne 'CADCAM-Rust' -or $claims.scope -cne 'full' -or
            $claims.machine_code -cnotmatch '\A[0-9a-f]{64}\z') { throw '客户包许可证内容无效。' }
        if ($claims.expires_at -and $claims.expires_at -le [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()) {
            throw '客户包许可证已到期。'
        }
        $activation = '许可证已放在程序旁。请在对应机器上解压整个包并启动，即可激活。'
    }
    $target = 'x86_64-pc-windows-gnu'
    Write-Host '==> 读取构建依赖'
    $metadataText = & cargo metadata --offline --format-version 1 --filter-platform $target 2>$null
    if ($LASTEXITCODE -ne 0) {
        $metadataText = & cargo metadata --format-version 1 --filter-platform $target
        if ($LASTEXITCODE -ne 0) { throw '无法准备 Cargo 依赖。' }
    }
    $job.inputs['Cargo.lock'] = (Get-FileHash -LiteralPath 'Cargo.lock' -Algorithm SHA256).Hash
    $metadata = $metadataText | ConvertFrom-Json
    $app = $metadata.packages | Where-Object { $_.name -eq 'cad-app' -and -not $_.source } | Select-Object -First 1
    if (-not $app) { throw '找不到 cad-app 构建目标。' }
    $output = [IO.Path]::GetFullPath($job.output)
    [void][IO.Directory]::CreateDirectory($output)
    $safeName = ($product.name -replace '[^\p{L}\p{N}._-]', '_').Trim('.', '_')
    if ($safeName.Length -gt 40) { $safeName = $safeName.Substring(0, 40) }
    $name = "CADCAM-$safeName-$($app.version)-win64-" + [DateTime]::UtcNow.ToString('yyyyMMdd-HHmmss') + '-' + [Guid]::NewGuid().ToString('N').Substring(0, 8)
    $staging = New-ChildPath $output ('.' + $name + '.building')
    $final = New-ChildPath $output $name
    $record = New-ChildPath $output ($name + '.build')
    $archive = New-ChildPath $output ($name + '.zip')
    $archiveTemporary = New-ChildPath $output ($name + '.zip.tmp')
    [void][IO.Directory]::CreateDirectory($staging)
    [void][IO.Directory]::CreateDirectory($record)
    foreach ($file in $job.inputs.Keys) {
        Copy-Item -LiteralPath (Join-Path $root $file) -Destination (Join-Path $record ([IO.Path]::GetFileName($file)))
    }
    Copy-Item -LiteralPath (Join-Path $root 'rust-toolchain.toml') -Destination $record
    Copy-Item -LiteralPath (Join-Path $root '.cargo\config.toml') -Destination (Join-Path $record 'cargo-config.toml')
    $revision = (& git rev-parse HEAD).Trim()
    if ($LASTEXITCODE -ne 0) { throw '无法记录 Git 版本。' }
    $dirty = @(& git status --porcelain)
    if ($LASTEXITCODE -ne 0) { throw '无法记录工作区状态。' }
    $rustVersion = (& rustc --version).Trim(); $cargoVersion = (& cargo --version).Trim()
    Write-Host '==> Release 构建（锁定依赖，Windows GNU x64）'
    & cargo build -p cad-app --release --locked --target $target
    if ($LASTEXITCODE -ne 0) { throw 'Release 构建失败，客户包未生成。' }
    Assert-Inputs $job
    $executable = Join-Path $metadata.target_directory "$target\release\cad-app.exe"
    Copy-Item -LiteralPath $executable -Destination (Join-Path $staging 'cad-app.exe')
    Copy-Item -LiteralPath $brandingPath -Destination (Join-Path $staging 'release.cadcam-branding')
    if ($licensePath) { Copy-Item -LiteralPath $licensePath -Destination (Join-Path $staging 'license.cadcam-license') }
    $gcc = (Get-Command gcc -ErrorAction Stop).Source
    Write-Host '==> 检查并收集 PE 运行依赖'
    $runtime = @(Copy-Runtime $executable $staging $gcc)
    $licenses = Join-Path $staging 'licenses'; $sources = Join-Path $licenses 'sources'
    [void][IO.Directory]::CreateDirectory($sources)
    $resolved = [Collections.Generic.HashSet[string]]::new()
    foreach ($node in $metadata.resolve.nodes) { [void]$resolved.Add($node.id) }
    $dependencies = @($metadata.packages | Where-Object { $_.source -and $resolved.Contains($_.id) } | Sort-Object name, version)
    $notices = [Collections.Generic.List[string]]::new()
    $notices.Add("# Third-party notices`n`n本目录保留本构建依赖的声明与源码材料。原始版权、许可证及字体/资源许可位于 sources 目录的归档中。Cargo .crate 是 gzip 压缩的 tar 源码包。`n")
    $manifest = [Collections.Generic.List[object]]::new()
    $index = 0
    foreach ($dependency in $dependencies) {
        if ($dependency.source -notlike 'registry+*' -or -not $dependency.license) { throw "请先核对非 registry 或无许可声明的依赖：$($dependency.name)" }
        $sourceDirectory = Split-Path -Parent $dependency.manifest_path
        $sourceName = "$($dependency.name)-$($dependency.version).zip"
        if ($sourceName -notmatch '^[a-zA-Z0-9_.+-]+\.zip$') { throw '依赖归档名称无效。' }
        $registrySource = Split-Path -Parent $sourceDirectory
        $registry = Split-Path -Parent (Split-Path -Parent $registrySource)
        $cacheName = "$($dependency.name)-$($dependency.version).crate"
        $cached = Join-Path $registry "cache\$(Split-Path -Leaf $registrySource)\$cacheName"
        if (Test-Path -LiteralPath $cached -PathType Leaf) {
            $sourceName = $cacheName
            Copy-Item -LiteralPath $cached -Destination (Join-Path $sources $sourceName)
        } else {
            if (Get-ChildItem -LiteralPath $sourceDirectory -Recurse -Force -Attributes ReparsePoint | Select-Object -First 1) { throw '依赖源码包含链接，请核对后再归档。' }
            [IO.Compression.ZipFile]::CreateFromDirectory($sourceDirectory, (Join-Path $sources $sourceName), [IO.Compression.CompressionLevel]::Fastest, $false)
        }
        $notices.Add("- $($dependency.name) $($dependency.version) — $($dependency.license) — $($dependency.repository) — sources/$sourceName")
        $manifest.Add([ordered]@{ name = $dependency.name; version = $dependency.version; license = $dependency.license; repository = $dependency.repository; source_archive = "sources/$sourceName" })
        $index++
        if ($index % 25 -eq 0) { Write-Host "==> 依赖源码及许可归档 $index / $($dependencies.Count)" }
    }
    [IO.File]::WriteAllLines((Join-Path $licenses 'THIRD_PARTY_NOTICES.md'), $notices, [Text.UTF8Encoding]::new($false))
    Write-Json (Join-Path $licenses 'dependencies.json') $manifest.ToArray()
    $mingwLicenseRoot = Join-Path (Split-Path -Parent (Split-Path -Parent $gcc)) 'licenses'
    foreach ($component in @('gcc', 'mingw-w64', 'winpthreads')) {
        $source = Join-Path $mingwLicenseRoot $component
        if (-not (Test-Path -LiteralPath $source)) { throw "缺少 GNU 许可材料：$source，请使用带许可目录的工具链。" }
        Copy-Item -LiteralPath $source -Destination (Join-Path $licenses "GNU-$component") -Recurse
    }
    $sysroot = (& rustc --print sysroot).Trim()
    if ($LASTEXITCODE -ne 0) { throw '无法定位 Rust 许可材料。' }
    $rustDocs = Join-Path $sysroot 'share\doc\rust'
    $rustNotices = Join-Path $licenses 'Rust'
    [void][IO.Directory]::CreateDirectory($rustNotices)
    Copy-Item -LiteralPath (Join-Path $rustDocs 'licenses') -Destination (Join-Path $rustNotices 'licenses') -Recurse
    Get-ChildItem -LiteralPath $rustDocs -File -Filter 'COPYRIGHT*' | Copy-Item -Destination $rustNotices
    $buildInfo = [ordered]@{ product = $product.name; version = $app.version; target = $target; utc = [DateTimeOffset]::UtcNow.ToString('O'); revision = $revision; rust = $rustVersion; cargo = $cargoVersion; runtime = $runtime; dependency_count = $dependencies.Count; machine_license_included = [bool]$licensePath }
    Write-Json (Join-Path $staging 'build-info.json') $buildInfo
    Write-Json (Join-Path $record 'build-info.json') ([ordered]@{ build = $buildInfo; dirty_files = $dirty; inputs = $job.inputs; command = "cargo build -p cad-app --release --locked --target $target" })
    $instructions = @"
$($product.name) $($app.version)

将整个 ZIP 解压到可写目录，双击 cad-app.exe 或启动程序.cmd。
$activation
帮助按 F1 打开，技术支持：$($product.contact)
需要 Windows x64、可用的显卡驱动及中文系统字体；GPU/驱动兼容性以实际机器验收为准。
无法启动时双击“启动诊断.cmd”，把同目录的 startup.log 和 startup-launch.log 发给技术支持。若只生成一个文件，发送该文件即可。
若首次启动在图形初始化阶段意外退出，下一次启动会自动改用 DX12 并记住该选择。也可双击“DX12兼容启动.cmd”立即重试，日志另存到 startup-dx12.log；成功后同样会记住 DX12。
licenses/sources 保留依赖源码、版权与许可（包括 MPL 组件），不受本软件许可证限制。
签发工具和私钥由发行方保管。逐行播放不代表实际机床运行时间。
"@
    [IO.File]::WriteAllText((Join-Path $staging '开始使用.txt'), $instructions, [Text.UTF8Encoding]::new($false))
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'startup-diagnostics.cmd') -Destination (Join-Path $staging '启动诊断.cmd')
    $diagnostics = [IO.File]::ReadAllText((Join-Path $staging '启动诊断.cmd'))
    [IO.File]::WriteAllText((Join-Path $staging 'DX12兼容启动.cmd'), "@setlocal`r`n@set `"WGPU_BACKEND=dx12`"`r`n$diagnostics", [Text.Encoding]::ASCII)
    [IO.File]::WriteAllText((Join-Path $staging '启动程序.cmd'), "@echo off`r`ncd /d `"%~dp0`"`r`nstart `"`" `"%~dp0cad-app.exe`"`r`n", [Text.Encoding]::ASCII)
    Assert-Inputs $job
    $hashes = @(Get-ChildItem -LiteralPath $staging -File -Recurse | ForEach-Object {
        [ordered]@{ path = [IO.Path]::GetRelativePath($staging, $_.FullName); sha256 = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash }
    })
    Write-Json (Join-Path $staging 'files.sha256.json') $hashes
    Write-Host '==> 压缩客户包'
    [IO.Compression.ZipFile]::CreateFromDirectory($staging, $archiveTemporary, [IO.Compression.CompressionLevel]::Fastest, $false)
    # All move targets were resolved and checked under the selected output directory above.
    [IO.Directory]::Move($staging, $final)
    [IO.File]::Move($archiveTemporary, $archive, $false)
    Write-Json (Join-Path $jobDirectory 'result.json') ([ordered]@{ directory = $final; archive = $archive; record = $record; sha256 = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash })
    Write-Host "==> 客户包已生成：$archive"
} catch {
    Write-Error "发行失败，未覆盖已有客户包。失败的 .building/.build 目录保留供检查：$($_.Exception.Message)"
    exit 1
} finally { Pop-Location }
