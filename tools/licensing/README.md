# 签发与授权

签发入口已合并到[发行与授权工具](../publisher/README.md)。原[启动授权工具.cmd](启动授权工具.cmd)打开同一界面。

[IssuerCrypto.cs](IssuerCrypto.cs) 提供离线签名与验证。新签发身份由发行工具自动生成，保存在 Windows 用户目录并由该用户的 DPAPI 保护。新许可证使用 RSA-PSS/SHA-256，签名覆盖内部产品 ID、许可证编号、机器码、签发时间、可选到期时间和范围。客户端保留旧许可证验签兼容。客户端与客户 ZIP 使用内嵌公钥及签名结果。已有旧身份可按[迁移说明](../publisher/README.md#旧签发身份迁移)一次性导入。
