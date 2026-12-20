//! Offline flags for server locations. No flag URLs or OS emoji fonts.
use super::*;

macro_rules! flags {
    ($($country:literal => $code:literal),* $(,)?) => {
        fn country_code(country: &str) -> &'static str {
            match country {
                $($country | $code => $code,)*
                _ => "",
            }
        }

        pub(super) fn flag(region: &str) -> Option<Arc<gpui::Image>> {
            match flag_code(region) {
                $($code => {
                    static IMAGE: std::sync::OnceLock<Arc<gpui::Image>> = std::sync::OnceLock::new();
                    Some(IMAGE.get_or_init(|| Arc::new(gpui::Image::from_bytes(
                        gpui::ImageFormat::Svg,
                        include_bytes!(concat!("../../../assets/flags/", $code, ".svg")).to_vec(),
                    ))).clone())
                },)*
                _ => None,
            }
        }
    };
}

flags! {
    "中国" => "cn",
    "美国" => "us",
    "日本" => "jp",
    "韩国" => "kr",
    "新加坡" => "sg",
    "英国" => "gb",
    "德国" => "de",
    "法国" => "fr",
    "荷兰" => "nl",
    "加拿大" => "ca",
    "澳大利亚" => "au",
    "俄罗斯" => "ru",
    "印度" => "in",
    "爱尔兰" => "ie",
    "瑞典" => "se",
    "瑞士" => "ch",
    "芬兰" => "fi",
    "挪威" => "no",
    "丹麦" => "dk",
    "意大利" => "it",
    "西班牙" => "es",
    "葡萄牙" => "pt",
    "波兰" => "pl",
    "比利时" => "be",
    "奥地利" => "at",
    "捷克" => "cz",
    "乌克兰" => "ua",
    "土耳其" => "tr",
    "以色列" => "il",
    "阿联酋" => "ae",
    "沙特阿拉伯" => "sa",
    "巴西" => "br",
    "墨西哥" => "mx",
    "阿根廷" => "ar",
    "智利" => "cl",
    "南非" => "za",
    "新西兰" => "nz",
    "马来西亚" => "my",
    "泰国" => "th",
    "越南" => "vn",
    "印度尼西亚" => "id",
    "菲律宾" => "ph",
    "卢森堡" => "lu",
    "罗马尼亚" => "ro",
    "匈牙利" => "hu",
    "希腊" => "gr",
    "保加利亚" => "bg",
    "立陶宛" => "lt",
    "拉脱维亚" => "lv",
    "爱沙尼亚" => "ee",
    "冰岛" => "is",
    "哈萨克斯坦" => "kz",
    "巴基斯坦" => "pk",
    "孟加拉" => "bd",
    "埃及" => "eg",
    "尼日利亚" => "ng",
    "肯尼亚" => "ke",
}

pub(super) fn region_code(region: &str) -> &'static str {
    let normalized = region
        .trim()
        .to_ascii_lowercase()
        .replace([' ', '　', '-', ',', '，'], "");
    let local = normalized
        .strip_prefix("中国")
        .or_else(|| normalized.strip_prefix("中國"))
        .or_else(|| normalized.strip_prefix("china"))
        .unwrap_or(&normalized);
    if local.starts_with("台湾")
        || local.starts_with("台灣")
        || local.starts_with("臺灣")
        || local.starts_with("taiwan")
        || local == "tw"
        || local == "twn"
    {
        return "tw";
    }
    if local.starts_with("香港") || local.starts_with("hongkong") || local == "hk" {
        return "hk";
    }
    if local.starts_with("澳门")
        || local.starts_with("澳門")
        || local.starts_with("macao")
        || local.starts_with("macau")
        || local == "mo"
    {
        return "mo";
    }
    if local != normalized {
        return "cn";
    }
    country_code(
        &region
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase(),
    )
}

// Only country flags are embedded. Keep the specific region in the label.
fn flag_code(region: &str) -> &str {
    match region {
        "tw" | "hk" | "mo" => "cn",
        other => other,
    }
}

pub(super) fn region_label(region: &str) -> &'static str {
    match region {
        "tw" => tr("中国台湾"),
        "hk" => tr("中国香港"),
        "mo" => tr("中国澳门"),
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regional_labels_share_the_chinese_flag() {
        for input in [
            "台湾",
            "中国台湾省 台北市",
            "臺灣",
            "TW",
            "Taiwan, China",
            "中国 香港",
            "Hong Kong",
            "澳门",
            "澳門",
            "mo",
        ] {
            let region = region_code(input);
            assert!(!region_label(region).is_empty());
            assert_eq!(flag_code(region), "cn");
            assert!(Arc::ptr_eq(&flag(region).unwrap(), &flag("cn").unwrap()));
        }
        assert_eq!(region_code("中国 北京市"), "cn");
        assert_eq!(region_code("日本 东京"), "jp");
        assert_eq!(region_code("US"), "us");
        assert!(flag(region_code("未知")).is_none());
    }
}
