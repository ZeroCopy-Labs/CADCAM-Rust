#Requires -Version 7.2
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type -Path (Join-Path $PSScriptRoot 'IssuerCrypto.cs')
[Windows.Forms.Application]::EnableVisualStyles()
$script:root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
$script:request = $null

function Show-IssuerError($ErrorRecord) {
    $message = $ErrorRecord.Exception.Message
    if ($ErrorRecord.Exception.InnerException) { $message = $ErrorRecord.Exception.InnerException.Message }
    [void][Windows.Forms.MessageBox]::Show($form, $message, '授权工具', 'OK', 'Error')
}

function Save-Text([string]$Path, [string]$Text, [bool]$Overwrite = $true) {
    $temporary = "$Path.tmp"
    try {
        [IO.File]::WriteAllText($temporary, $Text + [Environment]::NewLine, [Text.UTF8Encoding]::new($false))
        [IO.File]::Move($temporary, $Path, $Overwrite)
    } finally {
        if (Test-Path -LiteralPath $temporary) { Remove-Item -LiteralPath $temporary }
    }
}

function Get-PrivatePem {
    if (-not $privatePath.Text) { throw '请先生成或选择签发私钥。' }
    if (-not $password.Text) { throw '请输入签发私钥密码。' }
    if ((Get-Item -LiteralPath $privatePath.Text).Length -gt 16384) { throw '密钥文件过大。' }
    return [IO.File]::ReadAllText($privatePath.Text)
}

function Read-Request([string]$Path) {
    if ((Get-Item -LiteralPath $Path).Length -gt 65536) { throw '申请文件不能超过 64 KiB。' }
    $data = Get-Content -LiteralPath $Path -Raw -Encoding utf8 | ConvertFrom-Json -AsHashtable
    if ($data -isnot [Collections.IDictionary] -or $data.schema -ne 1 -or $data.product_id -cne 'CADCAM-Rust') {
        throw '不支持的申请格式或产品。'
    }
    if ($data.machine_code -isnot [string] -or $data.machine_code -cnotmatch '^[0-9a-f]{64}$' `
        -or $data.machine_source -cnotin @('smbios-uuid-v1', 'windows-machineguid-v1')) {
        throw '申请中的机器码或绑定方式无效。'
    }
    if ($data.issuer_key_id -isnot [string] -or $data.issuer_key_id -cnotmatch '^[0-9a-f]{64}$') {
        throw '该申请未绑定签发公钥。请先安装构建公钥，重新构建客户端后导出申请。'
    }
    if ($data.requested_customer -isnot [string] -or $data.requested_customer.Length -gt 200) {
        throw '申请客户名称无效。'
    }
    $script:request = $data
    $machine.Text = $data.machine_code
    $customer.Text = $data.requested_customer
    $status.Text = "已导入申请：$Path。签发前会检查私钥与客户端公钥是否匹配。"
}

$form = [Windows.Forms.Form]::new()
$form.Text = 'CAD/CAM 授权工具 · 离线许可证'
$form.StartPosition = 'CenterScreen'
$form.Size = [Drawing.Size]::new(900, 650)
$form.MinimumSize = [Drawing.Size]::new(780, 600)
$form.Font = [Drawing.Font]::new('Microsoft YaHei UI', 10)
$form.Icon = [Drawing.Icon]::new((Join-Path $script:root 'resource\G.ico'))
$layout = [Windows.Forms.TableLayoutPanel]::new()
$layout.Dock = 'Fill'
$layout.Padding = [Windows.Forms.Padding]::new(16)
$layout.ColumnCount = 2
$layout.RowCount = 9
[void]$layout.ColumnStyles.Add([Windows.Forms.ColumnStyle]::new('Absolute', 145))
[void]$layout.ColumnStyles.Add([Windows.Forms.ColumnStyle]::new('Percent', 100))
$form.Controls.Add($layout)

$intro = [Windows.Forms.Label]::new()
$intro.Text = '首次：设置密码 → 生成密钥 → 安装构建公钥 → 重建客户端。日常：导入客户申请 → 选择私钥并输入密码 → 签发许可证。私钥不要发给客户。'
$intro.Dock = 'Fill'
$layout.Controls.Add($intro, 0, 0)
$layout.SetColumnSpan($intro, 2)
[void]$layout.RowStyles.Add([Windows.Forms.RowStyle]::new('Absolute', 70))

function Add-Field([string]$Label, [int]$Row, [bool]$ReadOnly = $false) {
    $labelControl = [Windows.Forms.Label]::new()
    $labelControl.Text = $Label
    $labelControl.Dock = 'Fill'
    $labelControl.TextAlign = 'MiddleLeft'
    $layout.Controls.Add($labelControl, 0, $Row)
    $editor = [Windows.Forms.TextBox]::new()
    $editor.Dock = 'Fill'
    $editor.ReadOnly = $ReadOnly
    $layout.Controls.Add($editor, 1, $Row)
    [void]$layout.RowStyles.Add([Windows.Forms.RowStyle]::new('Absolute', 44))
    return $editor
}
$privatePath = Add-Field '签发私钥' 1 $true
$password = Add-Field '私钥密码' 2
$password.UseSystemPasswordChar = $true
$machine = Add-Field '客户机器码' 3 $true
$customer = Add-Field '授权客户名称' 4
$customer.MaxLength = 200

$expiryLabel = [Windows.Forms.Label]::new()
$expiryLabel.Text = '授权期限'
$expiryLabel.Dock = 'Fill'
$expiryLabel.TextAlign = 'MiddleLeft'
$layout.Controls.Add($expiryLabel, 0, 5)
$expiry = [Windows.Forms.FlowLayoutPanel]::new()
$expiry.Dock = 'Fill'
$permanent = [Windows.Forms.CheckBox]::new()
$permanent.Text = '永久授权'
$permanent.AutoSize = $true
$permanent.Checked = $true
$date = [Windows.Forms.DateTimePicker]::new()
$date.Format = 'Custom'
$date.CustomFormat = 'yyyy-MM-dd'
$date.Value = [DateTime]::Today.AddYears(1)
$date.Enabled = $false
$permanent.Add_CheckedChanged({ $date.Enabled = -not $permanent.Checked })
$expiry.Controls.Add($permanent)
$expiry.Controls.Add($date)
$layout.Controls.Add($expiry, 1, 5)
[void]$layout.RowStyles.Add([Windows.Forms.RowStyle]::new('Absolute', 44))

$hint = [Windows.Forms.Label]::new()
$hint.Text = '授权范围：完整 CAD/CAM。期限按发行机本地所选日期当日结束，客户端显示 UTC。使用 RSA-PSS/SHA-256，私钥以密码加密保存；不提供机器码编辑或任意载荷签名。'
$hint.Dock = 'Fill'
$layout.Controls.Add($hint, 0, 6)
$layout.SetColumnSpan($hint, 2)
[void]$layout.RowStyles.Add([Windows.Forms.RowStyle]::new('Absolute', 64))
$actions = [Windows.Forms.FlowLayoutPanel]::new()
$actions.Dock = 'Fill'
$actions.WrapContents = $true
$layout.Controls.Add($actions, 0, 7)
$layout.SetColumnSpan($actions, 2)
[void]$layout.RowStyles.Add([Windows.Forms.RowStyle]::new('Absolute', 94))

function Add-IssuerButton([string]$Text, [scriptblock]$Action) {
    $button = [Windows.Forms.Button]::new()
    $button.Text = $Text
    $button.AutoSize = $true
    $button.Height = 34
    $button.Padding = [Windows.Forms.Padding]::new(8, 0, 8, 0)
    $button.Add_Click($Action)
    $actions.Controls.Add($button)
}

Add-IssuerButton '生成签发密钥…' {
    $dialog = [Windows.Forms.SaveFileDialog]::new()
    $dialog.Filter = '加密签发私钥 (*.private.pem)|*.private.pem'
    $dialog.FileName = 'issuer.private.pem'
    $dialog.InitialDirectory = [Environment]::GetFolderPath('MyDocuments')
    try {
        if ($dialog.ShowDialog($form) -ne 'OK') { return }
        $path = [IO.Path]::GetFullPath($dialog.FileName)
        if ($path.StartsWith($script:root + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) {
            throw '私钥必须保存在项目目录之外，请选择单独保管的位置。'
        }
        if (-not $path.EndsWith('.private.pem', [StringComparison]::OrdinalIgnoreCase)) { throw '私钥文件名应以 .private.pem 结尾。' }
        if (Test-Path -LiteralPath $path) { throw '不会覆盖已有签发密钥，请选择新文件名或使用“选择私钥”。' }
        $publicPath = $path -replace '\.private\.pem$', '.public.pem'
        if (Test-Path -LiteralPath $publicPath) { throw '配套公钥文件已存在，请选择新的密钥文件名。' }
        $form.UseWaitCursor = $true
        $keys = [IssuerCrypto]::Create($password.Text)
        Save-Text $path $keys[0] $false
        $privatePath.Text = $path
        Save-Text $publicPath $keys[1] $false
        $status.Text = '已生成加密私钥和配套公钥，请备份私钥与密码，再安装构建公钥。'
    } catch { Show-IssuerError $_ } finally { $form.UseWaitCursor = $false; $dialog.Dispose() }
}
Add-IssuerButton '选择私钥…' {
    $dialog = [Windows.Forms.OpenFileDialog]::new()
    $dialog.Filter = '加密签发私钥 (*.private.pem)|*.private.pem'
    if ($dialog.ShowDialog($form) -eq 'OK') { $privatePath.Text = $dialog.FileName; $status.Text = '已选择私钥，请输入该密钥密码。' }
    $dialog.Dispose()
}
Add-IssuerButton '安装构建公钥' {
    try {
        $pem = Get-PrivatePem
        $public = [IssuerCrypto]::PublicKey($pem, $password.Text)
        $keyId = [IssuerCrypto]::KeyId($pem, $password.Text)
        $destination = Join-Path $script:root 'resource\license-public.pem'
        $previous = [IO.File]::ReadAllText($destination).Trim()
        if ($previous -and $previous -cne $public.Trim()) {
            $answer = [Windows.Forms.MessageBox]::Show($form, '将更换构建公钥。重建后，旧密钥签发的许可证不能用于新程序。是否继续？', '更换签发公钥', 'YesNo', 'Warning')
            if ($answer -ne 'Yes') { return }
        }
        Save-Text $destination $public
        $status.Text = "已安装公钥：$keyId。请通过发行工具重新构建客户端，再导出客户申请。"
    } catch { Show-IssuerError $_ }
}
Add-IssuerButton '导入客户申请…' {
    $dialog = [Windows.Forms.OpenFileDialog]::new()
    $dialog.Filter = '授权申请 (*.cadcam-request)|*.cadcam-request'
    try { if ($dialog.ShowDialog($form) -eq 'OK') { Read-Request $dialog.FileName } }
    catch { Show-IssuerError $_ } finally { $dialog.Dispose() }
}
Add-IssuerButton '签发许可证…' {
    $dialog = [Windows.Forms.SaveFileDialog]::new()
    $dialog.Filter = '许可证 (*.cadcam-license)|*.cadcam-license'
    $dialog.FileName = 'license.cadcam-license'
    try {
        if (-not $script:request) { throw '请先导入客户申请。' }
        if ([string]::IsNullOrWhiteSpace($customer.Text)) { throw '请填写授权客户名称。' }
        $pem = Get-PrivatePem
        $keyId = [IssuerCrypto]::KeyId($pem, $password.Text)
        if ($keyId -cne $script:request.issuer_key_id) { throw '该私钥与客户程序嵌入的公钥不匹配，请选择对应签发密钥。' }
        $now = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
        $expires = $null
        if (-not $permanent.Checked) {
            $expires = ([DateTimeOffset]($date.Value.Date.AddDays(1))).ToUnixTimeSeconds()
            if ($expires -le $now) { throw '请选择尚未到期的日期。' }
        }
        if ($dialog.ShowDialog($form) -ne 'OK') { return }
        $payload = [ordered]@{
            schema = 1
            purpose = 'CADCAM-Rust/offline-license/v1'
            product_id = 'CADCAM-Rust'
            license_id = [Guid]::NewGuid().ToString('D')
            customer = $customer.Text.Trim()
            machine_code = $script:request.machine_code
            machine_source = $script:request.machine_source
            issued_at = $now
            expires_at = $expires
            scope = 'full'
        }
        $bytes = [Text.Encoding]::UTF8.GetBytes(($payload | ConvertTo-Json -Compress -Depth 3))
        $envelope = [ordered]@{
            payload = [Convert]::ToBase64String($bytes)
            signature = [IssuerCrypto]::Sign($pem, $password.Text, $bytes)
        }
        Save-Text $dialog.FileName ($envelope | ConvertTo-Json -Depth 3)
        $status.Text = "许可证已签发：$($dialog.FileName)。仅向客户发送此文件。"
    } catch { Show-IssuerError $_ } finally { $dialog.Dispose() }
}

$status = [Windows.Forms.Label]::new()
$status.Text = '准备就绪。私钥和密码仅在本工具中使用，不会写入客户程序或构建日志。'
$status.Dock = 'Fill'
$status.AutoEllipsis = $true
$layout.Controls.Add($status, 0, 8)
$layout.SetColumnSpan($status, 2)
[void]$layout.RowStyles.Add([Windows.Forms.RowStyle]::new('Percent', 100))
try { [void]$form.ShowDialog() } finally { $password.Clear(); $form.Dispose() }
