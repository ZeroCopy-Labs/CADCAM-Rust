# 发行与授权工具

[发行与授权计划](../docs/程序发行与授权计划.md)

工具仅供发行人使用，不复制到客户发行包中。

| 工具 | 启动入口 | 当前能力 |
|---|---|---|
| 发行工具 | 双击 [publisher/启动发行工具.cmd](publisher/启动发行工具.cmd) | 编辑/签名资料、开发构建、Release 客户包；见[发行说明](publisher/README.md) |
| 授权工具 | 双击 [licensing/启动授权工具.cmd](licensing/启动授权工具.cmd) | 生成加密私钥、安装构建公钥、导入申请、签发永久/限期本机许可证；步骤见[授权说明](licensing/README.md) |

两个工具要求 Windows、PowerShell 7.2 或更新版本（pwsh 在 PATH），使用 Windows Forms，不需要 Python 或前端环境。默认资料保存到 [resource/product.json](../resource/product.json)，重建后更新 EXE 属性；旧 EXE 可导入签名资料更新显示名称。

授权工具需要 PowerShell 7.2 或以上。首次生成密钥、安装构建公钥并重建客户端后，还需导入本机许可证。开发版和正式版均不允许无有效公钥/许可证使用 CAD/CAM；未配置公钥的开发构建只能打开拦截页，Release 构建会拒绝无效公钥。私钥必须单独保存在项目之外，不发送给客户。

发行工具统一生成签名资料、客户包和构建归档。“关于软件”中 Ctrl+Shift 单击版本文字可展开导入入口。当前完成开发构建及静态检查，GUI、签发/激活、客户打包与部署由用户验收；尚未生成生产密钥或客户包。
