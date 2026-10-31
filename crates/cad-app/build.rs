#[path = "src/license_key.rs"]
mod license_key;
#[path = "src/product_info.rs"]
mod product_info;

fn main() {
    println!("cargo:rerun-if-changed=../../resource/product.json");
    println!("cargo:rerun-if-changed=../../resource/G.ico");
    println!("cargo:rerun-if-changed=src/product_info.rs");
    println!("cargo:rerun-if-changed=../../resource/license-public.pem");
    println!("cargo:rerun-if-changed=src/license_key.rs");
    let key = license_key::embedded().expect("请用授权工具安装有效的签发公钥");
    if std::env::var("PROFILE").as_deref() != Ok("debug") && key.is_none() {
        panic!("正式构建必须先用 tools/licensing 安装签发公钥，不能生成免授权发行版");
    }
    let info = product_info::ProductInfo::embedded().expect("请通过 tools/publisher 修正发行信息");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("../../resource/G.ico")
            .set("ProductName", &info.name)
            .set("FileDescription", &info.description)
            .set("CompanyName", &info.publisher)
            .set("Comments", &info.notes)
            .set("ProductVersion", env!("CARGO_PKG_VERSION"))
            .set("FileVersion", env!("CARGO_PKG_VERSION"))
            .compile()
            .expect("无法嵌入 Windows 图标和产品信息，请检查资源文件及 GNU 资源编译器");
    }
}
