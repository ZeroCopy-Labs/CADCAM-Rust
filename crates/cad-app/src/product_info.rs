//! Build-time product information. Display names never determine storage or project identity.
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProductInfo {
    pub name: String,
    pub publisher: String,
    pub contact: String,
    pub website: String,
    pub description: String,
    pub notes: String,
}

impl ProductInfo {
    pub fn embedded() -> Result<Self, String> {
        let info: Self = serde_json::from_str(include_str!("../../../resource/product.json"))
            .map_err(|error| format!("发行信息 JSON 无效：{error}"))?;
        if info.name.trim().is_empty() {
            return Err("软件名称不能为空".into());
        }
        for (label, value, limit) in [
            ("软件名称", &info.name, 80),
            ("发行方", &info.publisher, 120),
            ("联系方式", &info.contact, 300),
            ("网站", &info.website, 300),
            ("产品简介", &info.description, 1000),
            ("自定义说明", &info.notes, 4000),
        ] {
            if value.chars().count() > limit || value.contains('\0') {
                return Err(format!("{label}不能包含空字符，且不能超过 {limit} 个字符"));
            }
        }
        if info.name.contains(['\r', '\n']) || info.publisher.contains(['\r', '\n']) {
            return Err("软件名称和发行方不能换行".into());
        }
        Ok(info)
    }
}
