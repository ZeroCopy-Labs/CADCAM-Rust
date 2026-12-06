# Shared operations for the publisher GUI. Signing identity stays in the current Windows profile.
function Write-PublisherFile([string]$Path, [byte[]]$Bytes, [switch]$NewFile) {
    $path = [IO.Path]::GetFullPath($Path)
    if (-not $NewFile -and [IO.File]::Exists($path) -and
        (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ceq
        [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($Bytes))) { return }
    $temporary = $path + '.' + [Guid]::NewGuid().ToString('N') + '.tmp'
    try {
        [IO.File]::WriteAllBytes($temporary, $Bytes)
        [IO.File]::Move($temporary, $path, -not $NewFile)
    } finally {
        if ([IO.File]::Exists($temporary)) { [IO.File]::Delete($temporary) }
    }
}

function Get-ProductData {
    $data = [ordered]@{}
    foreach ($key in $script:fields.Keys) { $data[$key] = $script:editors[$key].Text }
    Assert-Product $data
    return $data
}

function Get-IssuerDirectory {
    return (Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'CADCAM-Rust\Publisher')
}

function Save-ManagedIssuer([Security.Cryptography.RSA]$Key, [string]$Path) {
    [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($Path))
    $plain = $Key.ExportPkcs8PrivateKey()
    try {
        $protected = [Security.Cryptography.ProtectedData]::Protect($plain, $null, 'CurrentUser')
        Write-PublisherFile $Path $protected -NewFile
    } finally { [Array]::Clear($plain, 0, $plain.Length) }
}

function Get-ConfiguredIssuerId {
    $path = Join-Path $script:projectRoot 'resource\license-public.pem'
    if (Test-Path -LiteralPath $path -PathType Leaf) {
        $public = [IO.File]::ReadAllText($path)
        if ($public.Trim()) { return [IssuerCrypto]::PublicKeyId($public) }
    }
}

function Get-ReleaseIssuer {
    $configuredId = Get-ConfiguredIssuerId
    $directory = Get-IssuerDirectory
    $path = Join-Path $directory 'issuer.bin'
    $migrated = $null
    if ($configuredId) {
        $migrated = Join-Path $directory "$configuredId.bin"
        if (Test-Path -LiteralPath $migrated -PathType Leaf) { $path = $migrated }
    }
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        $newKey = [Security.Cryptography.RSA]::Create(3072)
        try {
            Save-ManagedIssuer $newKey $path
        } catch [IO.IOException] {
            if (-not [IO.File]::Exists($path)) { throw }
        } finally { $newKey.Dispose() }
    }
    $bytes = [IO.File]::ReadAllBytes($path)
    $plain = [Security.Cryptography.ProtectedData]::Unprotect($bytes, $null, 'CurrentUser')
    $key = $null
    try {
        $key = [IssuerCrypto]::OpenManaged($plain)
        $public = $key.ExportSubjectPublicKeyInfoPem()
        $id = [IssuerCrypto]::PublicKeyId($public)
        if ($path -eq $migrated -and $id -cne $configuredId) {
            throw '本机迁移的签发身份与项目公钥不匹配。'
        }
        return @{ Key = $key; Public = $public; Id = $id }
    } catch {
        if ($key) { $key.Dispose() }
        throw
    } finally { [Array]::Clear($plain, 0, $plain.Length) }
}

function Use-ReleaseIssuer($Issuer, [switch]$ForBuild) {
    $configuredId = Get-ConfiguredIssuerId
    if ($configuredId -ceq $Issuer.Id) { return $true }
    if ($configuredId) {
        if (-not $ForBuild) { throw '当前客户端使用旧签发身份。请先迁移旧身份，或构建使用本机身份的新客户端。' }
        $answer = [Windows.Forms.MessageBox]::Show(
            $script:form,
            '此项目已有签发身份。切换后，使用旧身份签发的许可证无法用于新构建。要改用本机签发身份并继续构建吗？',
            '切换签发身份', 'YesNo', 'Warning', 'Button2')
        if ($answer -ne 'Yes') { return $false }
    }
    $path = Join-Path $script:projectRoot 'resource\license-public.pem'
    Write-PublisherFile $path ([Text.Encoding]::UTF8.GetBytes($Issuer.Public))
    return $true
}

function Import-LegacyIssuer([string]$Path) {
    $id = Get-ConfiguredIssuerId
    if (-not $id) { throw '项目需保留旧构建使用的公钥，才能迁移对应的身份。' }
    if ((Get-Item -LiteralPath $Path).Length -gt 16384) { throw '旧密钥文件过大。' }
    $password = Read-Host '输入旧密钥密码以完成一次性迁移' -MaskInput
    $key = [IssuerCrypto]::OpenLegacy([IO.File]::ReadAllText($Path), $password)
    try {
        $public = $key.ExportSubjectPublicKeyInfoPem()
        if ([IssuerCrypto]::PublicKeyId($public) -cne $id) { throw '旧签发身份与项目当前公钥不匹配。' }
        Save-ManagedIssuer $key (Join-Path (Get-IssuerDirectory) "$id.bin")
    } finally {
        $key.Dispose()
        $password = $null
    }
}

function New-PublisherSignature($Payload, $Issuer) {
    $bytes = [Text.Encoding]::UTF8.GetBytes(($Payload | ConvertTo-Json -Depth 4 -Compress))
    return ([ordered]@{
        payload = [Convert]::ToBase64String($bytes)
        signature = [IssuerCrypto]::Sign($Issuer.Key, $bytes)
    } | ConvertTo-Json -Depth 3)
}

function New-SignedBranding($Issuer) {
    $payload = [ordered]@{
        schema = 1; purpose = 'CADCAM-Rust/branding/v1'; product_id = 'CADCAM-Rust'
        issued_at = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds(); product = (Get-ProductData)
    }
    return (New-PublisherSignature $payload $Issuer)
}

function Read-MachineCode([string]$Text) {
    $code = $Text.Trim().ToLowerInvariant()
    if ($code -cnotmatch '\A[0-9a-f]{64}\z') { throw '机器码应为 64 位十六进制字符。请复制完整机器码。' }
    return $code
}

function Import-LicenseRequest([string]$Path) {
    if ((Get-Item -LiteralPath $Path).Length -gt 65536) { throw '机器码文件不能超过 64 KiB。' }
    $text = [IO.File]::ReadAllText($Path)
    if ($text.TrimStart().StartsWith('{')) {
        $data = $text | ConvertFrom-Json -AsHashtable
        if ($data.schema -notin @(1, 2) -or $data.product_id -cne 'CADCAM-Rust' -or
            $data.issuer_key_id -cnotmatch '\A[0-9a-f]{64}\z') { throw '申请文件的产品或公钥摘要无效。' }
        $script:machineInput.Text = Read-MachineCode $data.machine_code
        $script:importedRequest = @{ Code = $script:machineInput.Text; Issuer = $data.issuer_key_id }
    } else {
        $script:machineInput.Text = Read-MachineCode $text
        $script:importedRequest = $null
    }
}

function New-SignedLicense($Issuer, [switch]$ForPackage) {
    $code = Read-MachineCode $script:machineInput.Text
    if (-not $ForPackage -and $script:importedRequest -and $script:importedRequest.Code -ceq $code -and
        $script:importedRequest.Issuer -cne $Issuer.Id) {
        throw '本机签发身份与申请文件中的公钥不匹配。可为该机器构建新的已授权客户包。'
    }
    $now = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
    $expires = $null
    if ($script:limitLicense.Checked) {
        $expires = ([DateTimeOffset]($script:licenseDate.Value.Date.AddDays(1))).ToUnixTimeSeconds()
        if ($expires -le $now) { throw '请选择尚未到期的日期。' }
    }
    return (New-PublisherSignature ([ordered]@{
        schema = 2; purpose = 'CADCAM-Rust/offline-license/v2'; product_id = 'CADCAM-Rust'
        license_id = [Guid]::NewGuid().ToString('D'); machine_code = $code
        issued_at = $now; expires_at = $expires; scope = 'full'
    }) $Issuer)
}

function Start-PublisherBuild([string]$ScriptPath, [string]$Kind, [string]$JobFile = '') {
    [void][IO.Directory]::CreateDirectory((Join-Path $script:projectRoot 'build'))
    $arguments = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$ScriptPath`"")
    if ($JobFile) { $arguments += @('-JobFile', "`"$JobFile`"") }
    $script:buildProcess = Start-Process -FilePath (Get-Command pwsh -ErrorAction Stop).Source `
        -ArgumentList $arguments -WorkingDirectory $script:projectRoot -WindowStyle Hidden -PassThru `
        -RedirectStandardOutput $script:buildLog -RedirectStandardError $script:buildErrorLog
    $script:buildKind = $Kind
    $actions.Enabled = $false; $releaseActions.Enabled = $false
    $script:status.Text = "正在$Kind，完成后显示结果。请勿同时修改构建输入或重复构建。"
    $timer.Start()
}

function New-ReleaseJob([string]$OutputDirectory, [string]$SignedBranding, [string]$SignedLicense = '') {
    $directory = Join-Path $script:projectRoot ('build\publisher-jobs\' + [Guid]::NewGuid().ToString('N'))
    [void][IO.Directory]::CreateDirectory($directory)
    [IO.File]::WriteAllText((Join-Path $directory 'release.cadcam-branding'), $SignedBranding, [Text.UTF8Encoding]::new($false))
    $hashes = [ordered]@{}
    foreach ($file in @('resource/product.json', 'resource/license-public.pem', 'resource/G.ico')) {
        $path = Join-Path $script:projectRoot $file
        $hashes[$file] = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash
    }
    $job = [ordered]@{
        schema = 1; output = [IO.Path]::GetFullPath($OutputDirectory); inputs = $hashes
        branding_sha256 = (Get-FileHash -LiteralPath (Join-Path $directory 'release.cadcam-branding') -Algorithm SHA256).Hash
    }
    if ($SignedLicense) {
        $license = Join-Path $directory 'license.cadcam-license'
        [IO.File]::WriteAllText($license, $SignedLicense, [Text.UTF8Encoding]::new($false))
        $job['license_sha256'] = (Get-FileHash -LiteralPath $license -Algorithm SHA256).Hash
    }
    $path = Join-Path $directory 'job.json'
    [IO.File]::WriteAllText($path, ($job | ConvertTo-Json -Depth 4), [Text.UTF8Encoding]::new($false))
    $script:releaseResult = Join-Path $directory 'result.json'
    return $path
}
