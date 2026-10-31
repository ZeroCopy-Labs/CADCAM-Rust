# 离线授权工具

[工具入口](../README.md) · [发行与授权计划](../../docs/程序发行与授权计划.md)

双击 [启动授权工具.cmd](启动授权工具.cmd) 打开中文 Windows Forms 界面。要求 Windows 和 PowerShell 7.2 或更新版本，`pwsh` 在 PATH。不需要安装 Python、OpenSSL 或独立 .NET SDK；[IssuerCrypto.cs](IssuerCrypto.cs) 由 PowerShell 的 .NET 环境编译。

## 首次配置签发身份

1. 在密码框填写至少 12 个字符的密钥密码，点击“生成签发密钥…”。
2. 在项目目录之外选择 `issuer.private.pem`，同时生成配套 `issuer.public.pem`。已有私钥不会被覆盖，请备份私钥和密码；工具不会替你恢复遗失密码。
3. 点击“安装构建公钥”，将配套公钥写入 [resource/license-public.pem](../../resource/license-public.pem)。这是可随源码分发的公钥，私钥仍留在发行人选择的位置。
4. 使用[发行工具](../publisher/启动发行工具.cmd)重新构建客户端，再导出申请并签发本机许可证。开发版与正式版采用相同的运行权限检查；无有效公钥时只进入拦截页，CAD 导入导出/编辑、CAM 规划等都不能使用，申请导出和许可证导入也需先配置公钥。Release 缺少或公钥无效会构建失败。

## 给客户签发

1. 客户在激活页面或“帮助 → 软件授权”填写客户名称，导出 `.cadcam-request` 文件交给你。
2. 在授权工具中选择对应私钥、输入密码，并导入客户申请；申请中的机器码只读，不手工编辑。
3. 填写授权客户名称，选择永久授权或到期日期，点击“签发许可证…”。到期日期按发行机本地当天结束计算，客户端显示 UTC；当前范围固定为完整 CAD/CAM。
4. 只把生成的 `.cadcam-license` 文件交给客户；客户导入后立即生效，不用重启。工具会先检查私钥是否对应客户程序内嵌公钥，避免签错发行版本。

更换机器或主板后重新申请、签发。优先绑定固件 UUID；固件不可用时回退到 Windows MachineGuid，此时重装系统也可能改变机器码。申请只包含机器摘要和来源类型，不含原始硬件编号，不自动联网。

## 文件与签名约定

- 使用 RSA 3072 位密钥（兼容导入 4096 位，指数 65537）、RSA-PSS/SHA-256，PSS 盐长为 32 字节；工具使用 .NET 密码库，客户端使用 RustCrypto 仅验签。
- 私钥为密码加密 PKCS#8 PEM，使用 AES-256-CBC/PBKDF2-SHA-256、200000 次迭代。客户端仅接收 SPKI 公钥。
- 许可证外层为 JSON：`payload` 是原始 UTF-8 载荷字节的 Base64，`signature` 是这些字节的签名 Base64。签名先验证，内容再解析，不依赖两种语言的 JSON 字段排序。
- 载荷包含 schema、固定用途 `CADCAM-Rust/offline-license/v1`、产品标识、许可证编号、客户、机器码/来源、签发时间、可选到期时间和 `full` 范围。显示名称变化不会改变产品身份或授权。
- 客户端限制许可证文件 64 KiB、解码载荷 16 KiB，核对签名、用途、产品、机器、范围及时间；导入失败不覆盖已有许可证。授权文件每 30 秒重新检查，操作入口即时检查到期时间。
- 纯离线期限无法可靠防止系统时间回拨，且机器标识不等于硬件防克隆。首版建议以永久授权为主；联网租约和硬件密钥未实现。

私钥、密码和本工具不得进入客户发行包。`.private.pem`、客户申请和许可证已加入 Git 忽略规则；不要通过改扩展名把它们提交。更换构建公钥会使旧密钥签发的许可证不能用于重新构建的客户端，工具会明确确认。

签名 API 参考：[微软 RSA.SignData](https://learn.microsoft.com/en-us/dotnet/api/system.security.cryptography.rsa.signdata)、[RustCrypto RSA-PSS](https://docs.rs/rsa/0.9.10/rsa/pss/index.html)。本批仅完成构建/脚本语法/C# 编译与静态核对，未创建生产密钥或运行签发、激活、到期及换机功能验收。
