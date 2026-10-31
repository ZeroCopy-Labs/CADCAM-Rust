# Dot-sourced after the product editor, before its timer and dialog are started.
$script:packageScript = Join-Path $PSScriptRoot 'package.ps1'
$releaseLayout = [Windows.Forms.TableLayoutPanel]::new()
$releaseLayout.Dock = 'Fill'; $releaseLayout.Padding = [Windows.Forms.Padding]::new(16)
$releaseLayout.ColumnCount = 3; $releaseLayout.RowCount = 6
[void]$releaseLayout.ColumnStyles.Add([Windows.Forms.ColumnStyle]::new('Absolute', 110))
[void]$releaseLayout.ColumnStyles.Add([Windows.Forms.ColumnStyle]::new('Percent', 100))
[void]$releaseLayout.ColumnStyles.Add([Windows.Forms.ColumnStyle]::new('Absolute', 85))
$releaseTab.Controls.Add($releaseLayout)
$releaseIntro = [Windows.Forms.Label]::new()
$releaseIntro.Text = '选择授权工具生成的加密私钥。生成签名资料可单独更名；构建客户包会保存当前资料，执行 Release 构建并收集依赖及许可材料。密码不写入日志或后台命令。'
$releaseIntro.Dock = 'Fill'
$releaseLayout.Controls.Add($releaseIntro, 0, 0); $releaseLayout.SetColumnSpan($releaseIntro, 3)
[void]$releaseLayout.RowStyles.Add([Windows.Forms.RowStyle]::new('Absolute', 80))
foreach ($row in 1..3) { [void]$releaseLayout.RowStyles.Add([Windows.Forms.RowStyle]::new('Absolute', 44)) }
foreach ($field in @(@(1, '签发私钥'), @(2, '私钥密码'), @(3, '输出目录'))) {
    $label = [Windows.Forms.Label]::new(); $label.Text = $field[1]; $label.Dock = 'Fill'; $label.TextAlign = 'MiddleLeft'
    $releaseLayout.Controls.Add($label, 0, $field[0])
}
$script:signingKey = [Windows.Forms.TextBox]::new(); $script:signingKey.Dock = 'Fill'; $script:signingKey.ReadOnly = $true
$script:signingPassword = [Windows.Forms.TextBox]::new(); $script:signingPassword.Dock = 'Fill'; $script:signingPassword.UseSystemPasswordChar = $true
$script:outputPath = [Windows.Forms.TextBox]::new(); $script:outputPath.Dock = 'Fill'; $script:outputPath.ReadOnly = $true
$script:outputPath.Text = Join-Path $script:projectRoot 'build\releases'
$releaseLayout.Controls.Add($script:signingKey, 1, 1)
$releaseLayout.Controls.Add($script:signingPassword, 1, 2)
$releaseLayout.Controls.Add($script:outputPath, 1, 3)
$browseKey = [Windows.Forms.Button]::new(); $browseKey.Text = '选择…'; $browseKey.Dock = 'Fill'
$browseKey.Add_Click({
    $dialog = [Windows.Forms.OpenFileDialog]::new(); $dialog.Filter = '加密签发私钥 (*.private.pem)|*.private.pem'
    if ($dialog.ShowDialog($script:form) -eq 'OK') { $script:signingKey.Text = $dialog.FileName }
    $dialog.Dispose()
})
$releaseLayout.Controls.Add($browseKey, 2, 1)
$browseOutput = [Windows.Forms.Button]::new(); $browseOutput.Text = '选择…'; $browseOutput.Dock = 'Fill'
$browseOutput.Add_Click({
    $dialog = [Windows.Forms.FolderBrowserDialog]::new(); $dialog.Description = '选择客户包输出目录'
    if ($dialog.ShowDialog($script:form) -eq 'OK') { $script:outputPath.Text = $dialog.SelectedPath }
    $dialog.Dispose()
})
$releaseLayout.Controls.Add($browseOutput, 2, 3)
$releaseActions = [Windows.Forms.FlowLayoutPanel]::new(); $releaseActions.Dock = 'Fill'; $releaseActions.WrapContents = $true
$releaseLayout.Controls.Add($releaseActions, 0, 4); $releaseLayout.SetColumnSpan($releaseActions, 3)
[void]$releaseLayout.RowStyles.Add([Windows.Forms.RowStyle]::new('Absolute', 88))
$exportSigned = [Windows.Forms.Button]::new(); $exportSigned.Text = '生成签名发行资料…'; $exportSigned.AutoSize = $true; $exportSigned.Height = 36
$exportSigned.Add_Click({
    $dialog = [Windows.Forms.SaveFileDialog]::new(); $dialog.Filter = '签名发行资料 (*.cadcam-branding)|*.cadcam-branding'; $dialog.FileName = 'release.cadcam-branding'
    try {
        $signed = New-SignedBranding
        if ($dialog.ShowDialog($script:form) -eq 'OK') {
            [IO.File]::WriteAllText($dialog.FileName, $signed, [Text.UTF8Encoding]::new($false))
            $script:status.Text = "签名资料已生成：$($dialog.FileName)"
        }
    } catch { Show-ToolError $_.Exception.Message } finally { $dialog.Dispose() }
})
$releaseActions.Controls.Add($exportSigned)
$package = [Windows.Forms.Button]::new(); $package.Text = '保存并构建客户包'; $package.AutoSize = $true; $package.Height = 36
$package.Add_Click({
    try {
        $signed = New-SignedBranding
        Save-Product $script:productPath
        $job = New-ReleaseJob $signed
        Start-PublisherBuild $script:packageScript '构建客户包' $job
    } catch { Show-ToolError $_.Exception.Message }
})
$releaseActions.Controls.Add($package)
$openOutput = [Windows.Forms.Button]::new(); $openOutput.Text = '打开输出目录'; $openOutput.AutoSize = $true; $openOutput.Height = 36
$openOutput.Add_Click({
    try {
        if (-not (Test-Path -LiteralPath $script:outputPath.Text -PathType Container)) { throw '输出目录尚未生成。' }
        $start = [Diagnostics.ProcessStartInfo]::new($script:outputPath.Text); $start.UseShellExecute = $true
        [void][Diagnostics.Process]::Start($start)
    } catch { Show-ToolError $_.Exception.Message }
})
$releaseActions.Controls.Add($openOutput)
$releaseStatus = [Windows.Forms.Label]::new(); $releaseStatus.Dock = 'Fill'; $releaseStatus.AutoEllipsis = $true
$releaseLayout.Controls.Add($releaseStatus, 0, 5); $releaseLayout.SetColumnSpan($releaseStatus, 3)
[void]$releaseLayout.RowStyles.Add([Windows.Forms.RowStyle]::new('Percent', 100))
$script:status.Add_TextChanged({ $releaseStatus.Text = $script:status.Text })
$releaseStatus.Text = $script:status.Text
