# 签发与授权

通过[发行与授权工具](../publisher/README.md)签发许可证。

[IssuerCrypto.cs](IssuerCrypto.cs) 提供离线签名与验证。签发身份由发行工具自动生成，保存在 Windows 用户目录并由该用户的 DPAPI 保护。许可证使用 RSA-PSS/SHA-256，签名覆盖内部产品 ID、许可证编号、机器码、签发时间、可选到期时间和范围。客户端与客户 ZIP 使用内嵌公钥及签名结果。
