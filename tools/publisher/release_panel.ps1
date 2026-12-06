# Dot-sourced after the product editor, before its timer and dialog are started.
$script:packageScript = Join-Path $PSScriptRoot 'package.ps1'
$script:defaultReleaseDirectory = $PSScriptRoot
$script:packageOutputDirectory = $script:defaultReleaseDirectory
$releaseLayout = [Windows.Forms.TableLayoutPanel]::new()
$releaseLayout.Dock = 'Fill'; $releaseLayout.Padding = [Windows.Forms.Padding]::new(16)
$releaseLayout.ColumnCount = 3; $releaseLayout.RowCount = 5
[void]$releaseLayout.ColumnStyles.Add([Windows.Forms.ColumnStyle]::new('Absolute', 120))
[void]$releaseLayout.ColumnStyles.Add([Windows.Forms.ColumnStyle]::new('Percent', 100))
[void]$releaseLayout.ColumnStyles.Add([Windows.Forms.ColumnStyle]::new('Absolute', 85))
$releaseTab.Controls.Add($releaseLayout)
$releaseIntro = [Windows.Forms.Label]::new()
$releaseIntro.Text = '粘贴机器码即可签发许可证，或构建已授权客户包。机器码为空时发布通用包。'
$releaseIntro.Dock = 'Fill'
$releaseLayout.Controls.Add($releaseIntro, 0, 0); $releaseLayout.SetColumnSpan($releaseIntro, 3)
[void]$releaseLayout.RowStyles.Add([Windows.Forms.RowStyle]::new('Absolute', 80))
foreach ($row in 1..2) { [void]$releaseLayout.RowStyles.Add([Windows.Forms.RowStyle]::new('Absolute', 42)) }
foreach ($field in @(@(1, '机器码'), @(2, '授权期限'))) {
    $label = [Windows.Forms.Label]::new(); $label.Text = $field[1]; $label.Dock = 'Fill'; $label.TextAlign = 'MiddleLeft'
    $releaseLayout.Controls.Add($label, 0, $field[0])
}
$script:machineInput = [Windows.Forms.TextBox]::new()
$script:machineInput.Dock = 'Fill'
$script:machineInput.Font = [Drawing.Font]::new('Consolas', 12)
$releaseLayout.Controls.Add($script:machineInput, 1, 1)
$script:importedRequest = $null
$script:machineInput.Add_TextChanged({ $script:importedRequest = $null })
$importRequest = [Windows.Forms.Button]::new(); $importRequest.Text = '导入…'; $importRequest.Dock = 'Fill'
$importRequest.Add_Click({
    $dialog = [Windows.Forms.OpenFileDialog]::new()
    $dialog.Filter = '机器码文件 (*.cadcam-request;*.txt)|*.cadcam-request;*.txt'
    try {
        if ($dialog.ShowDialog($script:form) -eq 'OK') { Import-LicenseRequest $dialog.FileName }
    } catch { Show-ToolError $_.Exception.Message } finally { $dialog.Dispose() }
})
$releaseLayout.Controls.Add($importRequest, 2, 1)
$term = [Windows.Forms.FlowLayoutPanel]::new(); $term.Dock = 'Fill'
$script:limitLicense = [Windows.Forms.CheckBox]::new(); $script:limitLicense.Text = '指定到期日期'; $script:limitLicense.AutoSize = $true
$script:licenseDate = [Windows.Forms.DateTimePicker]::new(); $script:licenseDate.Format = 'Short'; $script:licenseDate.Enabled = $false
$script:limitLicense.Add_CheckedChanged({ $script:licenseDate.Enabled = $script:limitLicense.Checked })
$term.Controls.Add($script:limitLicense); $term.Controls.Add($script:licenseDate)
$releaseLayout.Controls.Add($term, 1, 2); $releaseLayout.SetColumnSpan($term, 2)

$releaseActions = [Windows.Forms.FlowLayoutPanel]::new(); $releaseActions.Dock = 'Fill'; $releaseActions.WrapContents = $true
$releaseLayout.Controls.Add($releaseActions, 0, 3); $releaseLayout.SetColumnSpan($releaseActions, 3)
[void]$releaseLayout.RowStyles.Add([Windows.Forms.RowStyle]::new('Absolute', 88))
function Add-ReleaseButton([string]$Text, [scriptblock]$Action) {
    $button = [Windows.Forms.Button]::new()
    $button.Text = $Text; $button.AutoSize = $true; $button.Height = 36
    $button.Add_Click($Action)
    $releaseActions.Controls.Add($button)
}
Add-ReleaseButton '签发许可证…' {
    $dialog = [Windows.Forms.SaveFileDialog]::new()
    $dialog.Filter = '许可证 (*.cadcam-license)|*.cadcam-license'
    $dialog.FileName = 'license.cadcam-license'
    $dialog.InitialDirectory = $script:defaultReleaseDirectory
    $issuer = $null
    try {
        if ($dialog.ShowDialog($script:form) -ne 'OK') { return }
        $issuer = Get-ReleaseIssuer
        $signed = New-SignedLicense $issuer
        if (Use-ReleaseIssuer $issuer) {
            Write-PublisherFile $dialog.FileName ([Text.Encoding]::UTF8.GetBytes($signed))
            $script:status.Text = "许可证已签发：$($dialog.FileName)"
        }
    } catch { Show-ToolError $_.Exception.Message } finally {
        if ($issuer) { $issuer.Key.Dispose() }
        $dialog.Dispose()
    }
}
$exportSigned = [Windows.Forms.Button]::new(); $exportSigned.Text = '生成签名发行资料…'; $exportSigned.AutoSize = $true; $exportSigned.Height = 36
$exportSigned.Add_Click({
    $dialog = [Windows.Forms.SaveFileDialog]::new(); $dialog.Filter = '签名发行资料 (*.cadcam-branding)|*.cadcam-branding'; $dialog.FileName = 'release.cadcam-branding'
    $dialog.InitialDirectory = $script:defaultReleaseDirectory
    $issuer = $null
    try {
        if ($dialog.ShowDialog($script:form) -ne 'OK') { return }
        $issuer = Get-ReleaseIssuer
        $signed = New-SignedBranding $issuer
        if (Use-ReleaseIssuer $issuer) {
            Write-PublisherFile $dialog.FileName ([Text.Encoding]::UTF8.GetBytes($signed))
            $script:status.Text = "签名资料已生成：$($dialog.FileName)"
        }
    } catch { Show-ToolError $_.Exception.Message } finally {
        if ($issuer) { $issuer.Key.Dispose() }
        $dialog.Dispose()
    }
})
$releaseActions.Controls.Add($exportSigned)
$package = [Windows.Forms.Button]::new(); $package.Text = '构建通用客户包'; $package.AutoSize = $true; $package.Height = 36
$script:machineInput.Add_TextChanged({
    $package.Text = if ([string]::IsNullOrWhiteSpace($script:machineInput.Text)) { '构建通用客户包' } else { '构建已授权客户包' }
})
$package.Add_Click({
    $dialog = [Windows.Forms.FolderBrowserDialog]::new()
    $dialog.Description = '选择客户包保存位置'
    $dialog.SelectedPath = $script:packageOutputDirectory
    $issuer = $null
    try {
        if ($dialog.ShowDialog($script:form) -ne 'OK') { return }
        $issuer = Get-ReleaseIssuer
        $license = if (-not [string]::IsNullOrWhiteSpace($script:machineInput.Text)) { New-SignedLicense $issuer -ForPackage } else { '' }
        $signed = New-SignedBranding $issuer
        if (-not (Use-ReleaseIssuer $issuer -ForBuild)) { return }
        Save-BuildResources
        $job = New-ReleaseJob -OutputDirectory $dialog.SelectedPath -SignedBranding $signed -SignedLicense $license
        Start-PublisherBuild $script:packageScript '构建客户包' $job
        $script:packageOutputDirectory = $dialog.SelectedPath
    } catch { Show-ToolError $_.Exception.Message } finally {
        if ($issuer) { $issuer.Key.Dispose() }
        $dialog.Dispose()
    }
})
$releaseActions.Controls.Add($package)
$openOutput = [Windows.Forms.Button]::new(); $openOutput.Text = '打开输出目录'; $openOutput.AutoSize = $true; $openOutput.Height = 36
$openOutput.Add_Click({
    try {
        $start = [Diagnostics.ProcessStartInfo]::new($script:packageOutputDirectory); $start.UseShellExecute = $true
        [void][Diagnostics.Process]::Start($start)
    } catch { Show-ToolError $_.Exception.Message }
})
$releaseActions.Controls.Add($openOutput)
Add-ReleaseButton '构建机器码工具' {
    try { Start-PublisherBuild (Join-Path $PSScriptRoot 'machine-code.ps1') '构建机器码工具' }
    catch { Show-ToolError $_.Exception.Message }
}
$releaseStatus = [Windows.Forms.Label]::new(); $releaseStatus.Dock = 'Fill'; $releaseStatus.AutoEllipsis = $true
$releaseLayout.Controls.Add($releaseStatus, 0, 4); $releaseLayout.SetColumnSpan($releaseStatus, 3)
[void]$releaseLayout.RowStyles.Add([Windows.Forms.RowStyle]::new('Percent', 100))
$script:status.Add_TextChanged({ $releaseStatus.Text = $script:status.Text })
$releaseStatus.Text = $script:status.Text
