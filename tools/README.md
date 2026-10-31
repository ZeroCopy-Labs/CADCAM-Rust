# 发行与授权工具

[发行与授权计划](../docs/程序发行与授权计划.md)

工具仅供发行人使用，不复制到客户发行包中。

| 工具 | 启动入口 | 当前能力 |
|---|---|---|
| 发行工具 | 双击 [publisher/启动发行工具.cmd](publisher/启动发行工具.cmd) | 图形化填写发行信息、导入/导出 JSON、保存构建默认信息、构建开发版 |
| 授权工具 | [licensing/README.md](licensing/README.md) | 第二批实现申请导入、密钥选择及许可证签发，当前尚不可签发 |

发行工具需要 Windows 与 PowerShell 7（`pwsh` 在 PATH），界面使用 Windows Forms，不需要额外安装 Python 或前端环境。开发构建仍使用仓库既有 Rust/GNU 工具链。配置保存到 [resource/product.json](../resource/product.json)，重新构建后生效；旧 EXE 不会因旁边增加 JSON 就被改名。

第一批产物尚未接入授权和客户打包，请作为开发版使用。后续 Release 打包及签名操作仍在发行工具内增加，不再分散新入口。
