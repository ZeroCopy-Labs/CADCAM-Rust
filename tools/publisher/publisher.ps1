#Requires -Version 7.2
[CmdletBinding()]
param([string]$MigrateIssuer)

$ErrorActionPreference = 'Stop'
Add-Type -Path (Join-Path $PSScriptRoot '..\licensing\IssuerCrypto.cs')
. (Join-Path $PSScriptRoot 'operations.ps1')
$script:projectRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
if ($MigrateIssuer) {
    Import-LegacyIssuer $MigrateIssuer
    Write-Host '原签发身份已迁移至当前 Windows 用户，原公钥继续使用。'
    return
}

Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[System.Windows.Forms.Application]::EnableVisualStyles()
$script:productPath = Join-Path $script:projectRoot 'resource\product.json'
$script:iconPath = Join-Path $script:projectRoot 'resource\G.ico'
$script:iconDraft = $null
$script:buildProcess = $null
$script:buildLog = Join-Path $script:projectRoot 'build\publisher-build.log'
$script:buildErrorLog = Join-Path $script:projectRoot 'build\publisher-build-error.log'
$script:fields = [ordered]@{
    name = @{ Label = '软件名称'; Limit = 80; Multi = $false }
    publisher = @{ Label = '发行方'; Limit = 120; Multi = $false }
    contact = @{ Label = '技术支持联系方式'; Limit = 300; Multi = $false }
    website = @{ Label = '网站'; Limit = 300; Multi = $false }
    description = @{ Label = '产品简介'; Limit = 1000; Multi = $true }
    notes = @{ Label = '自定义说明'; Limit = 4000; Multi = $true }
}
$script:editors = @{}

function Show-ToolError([string]$Message) {
    [void][Windows.Forms.MessageBox]::Show($script:form, $Message, '发行工具', 'OK', 'Error')
}

function Read-Product([string]$Path) {
    $data = Get-Content -LiteralPath $Path -Raw -Encoding utf8 | ConvertFrom-Json -AsHashtable
    if ($data -isnot [System.Collections.IDictionary]) { throw '发行信息必须是 JSON 对象。' }
    foreach ($key in $data.Keys) {
        if (-not $script:fields.Contains($key)) { throw "不支持的字段：$key" }
    }
    foreach ($key in $script:fields.Keys) {
        if (-not $data.ContainsKey($key) -or $data[$key] -isnot [string]) {
            throw "缺少或无效的字段：$key"
        }
    }
    Assert-Product $data
    # Validate the whole document before replacing any visible draft.
    foreach ($key in $script:fields.Keys) { $script:editors[$key].Text = $data[$key] }
    $script:status.Text = "已读取：$Path。保存构建信息后，重新构建生效。"
}

function Assert-Product($Data) {
    if ([string]::IsNullOrWhiteSpace($Data['name'])) { throw '软件名称不能为空。' }
    foreach ($key in $script:fields.Keys) {
        $field = $script:fields[$key]
        $value = $Data[$key]
        if ($value.Contains([char]0) -or $value.Length -gt $field.Limit) {
            throw "$($field.Label)不能包含空字符，且不能超过 $($field.Limit) 个字符。"
        }
    }
    if ($Data['name'] -match '[\r\n]' -or $Data['publisher'] -match '[\r\n]') {
        throw '软件名称和发行方不能换行。'
    }
}

function Save-Product([string]$Path) {
    $data = Get-ProductData
    $json = ($data | ConvertTo-Json -Depth 3) + [Environment]::NewLine
    Write-PublisherFile $Path ([Text.Encoding]::UTF8.GetBytes($json))
    $script:status.Text = "已保存：$Path。重新构建后，标题、帮助和 EXE 属性同步更新。"
}

function Save-BuildResources {
    Save-Product $script:productPath
    if ($script:iconDraft) { Write-PublisherFile $script:iconPath $script:iconDraft }
}

$script:form = [Windows.Forms.Form]::new()
$script:form.Text = 'CAD/CAM 发行与授权'
$script:form.StartPosition = 'CenterScreen'
$script:form.Size = [Drawing.Size]::new(900, 780)
$script:form.MinimumSize = [Drawing.Size]::new(700, 600)
$script:form.Font = [Drawing.Font]::new('Microsoft YaHei UI', 12)
if (Test-Path -LiteralPath $script:iconPath) { $script:form.Icon = [Drawing.Icon]::new($script:iconPath) }

$tabs = [Windows.Forms.TabControl]::new()
$tabs.Dock = 'Fill'
$detailsTab = [Windows.Forms.TabPage]::new('发行资料')
$releaseTab = [Windows.Forms.TabPage]::new('授权与发布')
$tabs.TabPages.Add($detailsTab)
$tabs.TabPages.Add($releaseTab)
$script:form.Controls.Add($tabs)
$layout = [Windows.Forms.TableLayoutPanel]::new()
$layout.Dock = 'Fill'
$layout.Padding = [Windows.Forms.Padding]::new(16)
$layout.ColumnCount = 2
$layout.RowCount = 10
[void]$layout.ColumnStyles.Add([Windows.Forms.ColumnStyle]::new('Absolute', 155))
[void]$layout.ColumnStyles.Add([Windows.Forms.ColumnStyle]::new('Percent', 100))
$detailsTab.Controls.Add($layout)

$intro = [Windows.Forms.Label]::new()
$intro.Text = '填写软件名称与发行资料，选择 Windows 图标，再到“授权与发布”构建客户包。程序版本由 Cargo 管理。'
$intro.Dock = 'Fill'
$intro.AutoSize = $true
$layout.Controls.Add($intro, 0, 0)
$layout.SetColumnSpan($intro, 2)
[void]$layout.RowStyles.Add([Windows.Forms.RowStyle]::new('Absolute', 62))

$row = 1
foreach ($key in $script:fields.Keys) {
    $field = $script:fields[$key]
    $label = [Windows.Forms.Label]::new()
    $label.Text = $field.Label
    $label.Dock = 'Fill'
    $label.TextAlign = 'MiddleLeft'
    $layout.Controls.Add($label, 0, $row)
    $editor = [Windows.Forms.TextBox]::new()
    $editor.Dock = 'Fill'
    $editor.Multiline = $field.Multi
    $editor.MaxLength = $field.Limit
    if ($field.Multi) { $editor.AcceptsReturn = $true; $editor.ScrollBars = 'Vertical' }
    $layout.Controls.Add($editor, 1, $row)
    $script:editors[$key] = $editor
    if ($field.Multi) {
        [void]$layout.RowStyles.Add([Windows.Forms.RowStyle]::new('Percent', 50))
    } else {
        [void]$layout.RowStyles.Add([Windows.Forms.RowStyle]::new('Absolute', 42))
    }
    $row++
}

$iconRow = [Windows.Forms.FlowLayoutPanel]::new(); $iconRow.Dock = 'Fill'
$iconPreview = [Windows.Forms.PictureBox]::new()
$iconPreview.Size = [Drawing.Size]::new(36, 36); $iconPreview.SizeMode = 'Zoom'
if ($script:form.Icon) { $iconPreview.Image = $script:form.Icon.ToBitmap() }
$iconRow.Controls.Add($iconPreview)
$selectIcon = [Windows.Forms.Button]::new(); $selectIcon.Text = '选择程序图标…'; $selectIcon.AutoSize = $true
$selectIcon.Add_Click({
    $dialog = [Windows.Forms.OpenFileDialog]::new(); $dialog.Filter = 'Windows 图标 (*.ico)|*.ico'
    try {
        if ($dialog.ShowDialog($script:form) -ne 'OK') { return }
        if ((Get-Item -LiteralPath $dialog.FileName).Length -gt 4MB) { throw 'ICO 文件不能超过 4 MiB。' }
        $bytes = [IO.File]::ReadAllBytes($dialog.FileName)
        $stream = [IO.MemoryStream]::new($bytes)
        try {
            $icon = [Drawing.Icon]::new($stream)
            try { $bitmap = $icon.ToBitmap() } finally { $icon.Dispose() }
        } finally { $stream.Dispose() }
        if ($iconPreview.Image) { $iconPreview.Image.Dispose() }
        $iconPreview.Image = $bitmap
        $script:iconDraft = $bytes
        $script:status.Text = '已选择图标。保存构建信息或打包时应用。'
    } catch { Show-ToolError $_.Exception.Message } finally { $dialog.Dispose() }
})
$iconRow.Controls.Add($selectIcon)
$layout.Controls.Add($iconRow, 1, 7)
[void]$layout.RowStyles.Add([Windows.Forms.RowStyle]::new('Absolute', 46))

$actions = [Windows.Forms.FlowLayoutPanel]::new()
$actions.Dock = 'Fill'
$actions.WrapContents = $true
$layout.Controls.Add($actions, 0, 8)
$layout.SetColumnSpan($actions, 2)
[void]$layout.RowStyles.Add([Windows.Forms.RowStyle]::new('Absolute', 94))

function Add-ToolButton([string]$Text, [scriptblock]$Action) {
    $button = [Windows.Forms.Button]::new()
    $button.Text = $Text
    $button.AutoSize = $true
    $button.Height = 34
    $button.Padding = [Windows.Forms.Padding]::new(8, 0, 8, 0)
    $button.Add_Click($Action)
    $actions.Controls.Add($button)
}

Add-ToolButton '导入资料…' {
    $dialog = [Windows.Forms.OpenFileDialog]::new()
    $dialog.Filter = '发行信息 (*.json)|*.json'
    if ($dialog.ShowDialog($script:form) -eq 'OK') {
        try { Read-Product $dialog.FileName } catch { Show-ToolError $_.Exception.Message }
    }
    $dialog.Dispose()
}
Add-ToolButton '导出资料…' {
    $dialog = [Windows.Forms.SaveFileDialog]::new()
    $dialog.Filter = '发行信息 (*.json)|*.json'
    $dialog.FileName = 'product.json'
    $dialog.InitialDirectory = $PSScriptRoot
    if ($dialog.ShowDialog($script:form) -eq 'OK') {
        try { Save-Product $dialog.FileName } catch { Show-ToolError $_.Exception.Message }
    }
    $dialog.Dispose()
}
Add-ToolButton '保存构建信息' {
    try { Save-BuildResources } catch { Show-ToolError $_.Exception.Message }
}
Add-ToolButton '保存并构建开发版' {
    $issuer = $null
    try {
        $issuer = Get-ReleaseIssuer
        if (-not (Use-ReleaseIssuer $issuer -ForBuild)) { return }
        Save-BuildResources
        Start-PublisherBuild (Join-Path $script:projectRoot 'build.ps1') '构建开发版'
    } catch { Show-ToolError $_.Exception.Message } finally {
        if ($issuer) { $issuer.Key.Dispose() }
    }
}
Add-ToolButton '查看构建日志' {
    try {
        $text = ''
        foreach ($path in @($script:buildLog, $script:buildErrorLog)) {
            if (Test-Path -LiteralPath $path) { $text += [IO.File]::ReadAllText($path) + "`r`n" }
        }
        if (-not $text) { $text = '尚无构建日志。' }
        $logForm = [Windows.Forms.Form]::new()
        $logForm.Text = '构建日志'
        $logForm.Size = [Drawing.Size]::new(850, 600)
        $logForm.StartPosition = 'CenterParent'
        $box = [Windows.Forms.TextBox]::new()
        $box.Dock = 'Fill'
        $box.Multiline = $true
        $box.ReadOnly = $true
        $box.ScrollBars = 'Both'
        $box.WordWrap = $false
        $box.Text = $text
        $logForm.Controls.Add($box)
        [void]$logForm.ShowDialog($script:form)
        $logForm.Dispose()
    } catch { Show-ToolError $_.Exception.Message }
}

$script:status = [Windows.Forms.Label]::new()
$script:status.Dock = 'Fill'
$script:status.AutoEllipsis = $true
$script:status.Text = '准备就绪'
$layout.Controls.Add($script:status, 0, 9)
$layout.SetColumnSpan($script:status, 2)
[void]$layout.RowStyles.Add([Windows.Forms.RowStyle]::new('Absolute', 62))

$timer = [Windows.Forms.Timer]::new()
. (Join-Path $PSScriptRoot 'release_panel.ps1')
$timer.Interval = 500
$timer.Add_Tick({
    if ($script:buildProcess -and -not $script:buildProcess.HasExited) {
        $stage = Get-Content -LiteralPath $script:buildLog -Tail 1 -Encoding utf8 -ErrorAction SilentlyContinue
        if ($stage) { $script:status.Text = $stage }
    }
    if ($script:buildProcess -and $script:buildProcess.HasExited) {
        $timer.Stop()
        $script:buildProcess.WaitForExit()
        $code = $script:buildProcess.ExitCode
        $script:buildProcess.Dispose()
        $script:buildProcess = $null
        $actions.Enabled = $true
        $releaseActions.Enabled = $true
        if ($code -eq 0) {
            if ($script:buildKind -eq '构建客户包') {
                try {
                    $result = Get-Content -LiteralPath $script:releaseResult -Raw -Encoding utf8 | ConvertFrom-Json
                    $script:status.Text = "客户包已生成：$($result.archive)；构建归档：$($result.record)"
                } catch { $script:status.Text = '构建进程结束，但没有可用的打包结果，请查看日志。'; Show-ToolError $script:status.Text }
            } elseif ($script:buildKind -eq '构建机器码工具') {
                $script:status.Text = '机器码工具已生成：build\机器码工具.exe，可单独发给用户。'
            } else { $script:status.Text = '构建成功：build\cargo\debug\cad-app.exe。当前构建仍为开发版。' }
        } else {
            $script:status.Text = "构建失败（退出码 $code），请查看构建日志。"
            Show-ToolError $script:status.Text
        }
    }
})
$script:form.Add_FormClosing({
    param($sender, $eventArgs)
    if ($script:buildProcess -and -not $script:buildProcess.HasExited) {
        $eventArgs.Cancel = $true
        [void][Windows.Forms.MessageBox]::Show($script:form, '构建仍在进行，请等待结束后关闭工具。', '发行工具')
    }
})

try {
    try { Read-Product $script:productPath } catch { Show-ToolError $_.Exception.Message }
    [void]$script:form.ShowDialog()
} finally {
    if ($iconPreview.Image) { $iconPreview.Image.Dispose() }
    $timer.Dispose()
    $script:form.Dispose()
}
