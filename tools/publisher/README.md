# 发行资料与客户包

[工具总入口](../README.md) · [授权工具](../licensing/README.md) · [发行计划](../../docs/程序发行与授权计划.md)

双击 [启动发行工具.cmd](启动发行工具.cmd)，要求 Windows、PowerShell 7.2 或更新版本。界面分为“发行资料”和“签名与客户包”，版本由 `crates/cad-app/Cargo.toml` 管理。

## 准备

通过授权工具在项目外生成加密私钥并安装构建公钥，备份私钥和密码，不交给客户。发行与授权使用同一公钥、不同的固定签名用途，不能相互替代。至少先完成一次开发构建，生成 `Cargo.lock`。

## 签名更名

在“发行资料”填写名称、发行方、技术支持、网站、简介和说明，可导入/导出 JSON 或保存构建默认资料。客户端不加载未签名 JSON。

在“签名与客户包”选择私钥、输入密码，点击“生成签名发行资料…”。软件中打开“帮助 → 关于软件”，按住 **Ctrl+Shift 单击版本文字**，展开“发行配置”并导入 `.cadcam-branding`。成功后立即更新标题及关于信息，保存于 `%APPDATA%/CADCAM-Rust/branding.cadcam-branding`；失败保留原信息，不改变授权。

启动优先使用有效的用户导入资料，其次使用 EXE 同目录 `release.cadcam-branding`，最后使用内嵌信息。EXE 属性、图标和版本需重新构建，运行时改名不会重写 EXE。

## 构建客户包

1. 确认资料，选择私钥、输入密码及输出目录，默认 `build/releases/`。
2. 点击“保存并构建客户包”。工具签名、保存资料后，在后台执行 `cargo build -p cad-app --release --locked --target x86_64-pc-windows-gnu`。
3. 完成后打开输出目录，只交付客户 ZIP；同名目录是解压内容，旁边 `.build` 是发行人归档。

后台只接收签名资料和输入摘要，不接收私钥、密码或密钥路径。资料、公钥、图标、锁文件或签名文件在构建期间变化会中止。输出使用唯一名称，不覆盖旧包；失败 `.building`/`.build` 资料保留，不自动递归删除。

客户包包含：

- 裁去符号的 Release EXE，正常发行构建不显示控制台，缺公钥不能构建。
- 签名资料、启动脚本和使用说明；操作帮助在 F1 中。
- PE 导入链需要的非系统 DLL，Windows/API-set DLL 不复制；缺依赖或非 x64 文件时失败。
- `licenses/` 中的声明及 registry 完整源码 ZIP，保留版权、字体/资源许可和 MPL 源码，另收集 Rust/GNU 许可材料；包体和归档时间会增加。
- 构建信息及 SHA-256 索引。摘要用于核对，不等于 Windows EXE 代码签名。

`.build` 另存精确 Cargo.lock、默认资料、公钥、图标、工具链/构建设置、Git 版本及未提交文件清单。客户包不含 tools、私钥、密码、客户许可证、项目源码或本机工艺配置。

需要 cargo/git/gcc/objdump、GNU 安装根的 licenses/gcc、licenses/mingw-w64、licenses/winpthreads 和 Rust 许可材料。当前按本机 Windows GNU 布局实现，不下载不明 DLL。日志在“发行资料”页查看。

本批确认开发构建、脚本语法、C# 编译和静态核对；没有生产密钥，没有运行 Release 打包、GUI、签名导入或客户机器验收。EXE 代码签名证书、安装器和自动更新不在本轮范围。

许可材料依据：[Mozilla MPL 分发说明](https://www.mozilla.org/en-US/MPL/2.0/FAQ/)。索引保留原始许可声明；最终客户文件和许可分支由发行人核对。
