# Shared operations for the publisher GUI. Passwords never reach background processes.
function Get-ProductData {
    $data = [ordered]@{}
    foreach ($key in $script:fields.Keys) { $data[$key] = $script:editors[$key].Text }
    Assert-Product $data
    return $data
}

function New-SignedBranding {
    $data = Get-ProductData
    if (-not $script:signingKey.Text -or -not $script:signingPassword.Text) { throw '请选择签发私钥并输入密码。' }
    if ((Get-Item -LiteralPath $script:signingKey.Text).Length -gt 16384) { throw '私钥文件过大。' }
    $private = [IO.File]::ReadAllText($script:signingKey.Text)
    $public = [IO.File]::ReadAllText((Join-Path $script:projectRoot 'resource\license-public.pem'))
    if (-not $public.Trim()) { throw '请先通过授权工具安装构建公钥。' }
    if ([IssuerCrypto]::KeyId($private, $script:signingPassword.Text) -cne [IssuerCrypto]::PublicKeyId($public)) {
        throw '私钥与构建公钥不匹配，请选择对应签发密钥。'
    }
    $payload = [ordered]@{
        schema = 1; purpose = 'CADCAM-Rust/branding/v1'; product_id = 'CADCAM-Rust'
        issued_at = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds(); product = $data
    }
    $bytes = [Text.Encoding]::UTF8.GetBytes(($payload | ConvertTo-Json -Depth 4 -Compress))
    return ([ordered]@{
        payload = [Convert]::ToBase64String($bytes)
        signature = [IssuerCrypto]::Sign($private, $script:signingPassword.Text, $bytes)
    } | ConvertTo-Json -Depth 3)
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

function New-ReleaseJob([string]$SignedBranding) {
    $directory = Join-Path $script:projectRoot ('build\publisher-jobs\' + [Guid]::NewGuid().ToString('N'))
    [void][IO.Directory]::CreateDirectory($directory)
    [IO.File]::WriteAllText((Join-Path $directory 'release.cadcam-branding'), $SignedBranding, [Text.UTF8Encoding]::new($false))
    $hashes = [ordered]@{}
    foreach ($file in @('resource/product.json', 'resource/license-public.pem', 'resource/G.ico', 'resource/G.svg', 'Cargo.lock')) {
        $hashes[$file] = (Get-FileHash -LiteralPath (Join-Path $script:projectRoot $file) -Algorithm SHA256).Hash
    }
    $job = [ordered]@{
        schema = 1; output = [IO.Path]::GetFullPath($script:outputPath.Text); inputs = $hashes
        branding_sha256 = (Get-FileHash -LiteralPath (Join-Path $directory 'release.cadcam-branding') -Algorithm SHA256).Hash
    }
    $path = Join-Path $directory 'job.json'
    [IO.File]::WriteAllText($path, ($job | ConvertTo-Json -Depth 4), [Text.UTF8Encoding]::new($false))
    $script:releaseResult = Join-Path $directory 'result.json'
    return $path
}
