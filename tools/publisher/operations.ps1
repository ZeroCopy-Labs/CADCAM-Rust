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
    $path = Join-Path (Get-IssuerDirectory) 'issuer.bin'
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
        if (-not $ForBuild) { throw '本机签发身份与项目公钥不匹配。请先构建使用本机身份的客户端。' }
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

function New-SignedLicense($Issuer) {
    $code = Read-MachineCode $script:machineInput.Text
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
