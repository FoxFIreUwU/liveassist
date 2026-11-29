//! Файлы оверлея, вшитые в программу при сборке. С диска во время работы не читается ничего,
//! поэтому оверлей не зависит от папки установки, а выйти «за папку» через `..` просто некуда.
//!
//! `wstyle.js`, `wfx.js`, `wchat.js`, `wplayer.js`, `wgoal.js`, `wviewers.js`, `wclock.js`, `wtext.js`, `wtheme.js`,
//! `walert.js` и `wmframe.js` — те же файлы, что рисуют предпросмотр в окне программы: так оверлей
//! и предпросмотр выглядят одинаково. После их правки программу нужно пересобрать.
pub const OVERLAY_HTML: &str = include_str!("../../overlay/overlay.html");
pub const OVERLAY_JS: &str = include_str!("../../overlay/overlay.js");
pub const WSTYLE_JS: &str = include_str!("../../../frontend/js/wstyle.js");
pub const WFX_JS: &str = include_str!("../../../frontend/js/wfx.js");
pub const WCHAT_JS: &str = include_str!("../../../frontend/js/wchat.js");
pub const WPLAYER_JS: &str = include_str!("../../../frontend/js/wplayer.js");
pub const WGOAL_JS: &str = include_str!("../../../frontend/js/wgoal.js");
pub const WINTER_JS: &str = include_str!("../../../frontend/js/winter.js");
pub const WVIEWERS_JS: &str = include_str!("../../../frontend/js/wviewers.js");
pub const WCLOCK_JS: &str = include_str!("../../../frontend/js/wclock.js");
pub const WTEXT_JS: &str = include_str!("../../../frontend/js/wtext.js");
pub const WTHEME_JS: &str = include_str!("../../../frontend/js/wtheme.js");
pub const WALERT_JS: &str = include_str!("../../../frontend/js/walert.js");
pub const WMFRAME_JS: &str = include_str!("../../../frontend/js/wmframe.js");
pub const WMEDIA_JS: &str = include_str!("../../overlay/wmedia.js");

/// Адрес файла (после `/overlay-assets/`) → содержимое.
pub fn script(name: &str) -> Option<&'static str> {
    match name {
        "overlay.js" => Some(OVERLAY_JS),
        "wstyle.js" => Some(WSTYLE_JS),
        "wfx.js" => Some(WFX_JS),
        "wchat.js" => Some(WCHAT_JS),
        "wplayer.js" => Some(WPLAYER_JS),
        "wgoal.js" => Some(WGOAL_JS),
        "winter.js" => Some(WINTER_JS),
        "wviewers.js" => Some(WVIEWERS_JS),
        "wclock.js" => Some(WCLOCK_JS),
        "wtext.js" => Some(WTEXT_JS),
        "wtheme.js" => Some(WTHEME_JS),
        "walert.js" => Some(WALERT_JS),
        "wmframe.js" => Some(WMFRAME_JS),
        "wmedia.js" => Some(WMEDIA_JS),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_files_are_embedded_and_not_empty() {
        for name in [
            "overlay.js",
            "wstyle.js",
            "wfx.js",
            "wchat.js",
            "wplayer.js",
            "wgoal.js",
            "winter.js",
            "wviewers.js",
            "wclock.js",
            "wtext.js",
            "wtheme.js",
            "walert.js",
            "wmframe.js",
            "wmedia.js",
        ] {
            assert!(
                script(name).map_or(false, |s| s.len() > 200),
                "{} пустой",
                name
            );
        }
        assert!(OVERLAY_HTML.contains("/overlay-assets/overlay.js"));
        assert!(script("../secret").is_none() && script("").is_none());
    }

    #[test]
    fn page_loads_scripts_in_the_right_order_from_its_own_address() {
        let a = OVERLAY_HTML.find("/overlay-assets/wstyle.js").unwrap();
        let fx = OVERLAY_HTML.find("/overlay-assets/wfx.js").unwrap();
        let b = OVERLAY_HTML.find("/overlay-assets/wchat.js").unwrap();
        let p = OVERLAY_HTML.find("/overlay-assets/wplayer.js").unwrap();
        let g = OVERLAY_HTML.find("/overlay-assets/wgoal.js").unwrap();
        let vw = OVERLAY_HTML.find("/overlay-assets/wviewers.js").unwrap();
        let cl = OVERLAY_HTML.find("/overlay-assets/wclock.js").unwrap();
        let tx = OVERLAY_HTML.find("/overlay-assets/wtext.js").unwrap();
        let th = OVERLAY_HTML.find("/overlay-assets/wtheme.js").unwrap();
        let w = OVERLAY_HTML.find("/overlay-assets/walert.js").unwrap();
        let mf = OVERLAY_HTML.find("/overlay-assets/wmframe.js").unwrap();
        let m = OVERLAY_HTML.find("/overlay-assets/wmedia.js").unwrap();
        let c = OVERLAY_HTML.find("/overlay-assets/overlay.js").unwrap();
        assert!(
            a < fx
                && fx < b
                && b < p
                && p < g
                && g < vw
                && vw < cl
                && cl < tx
                && tx < th
                && th < w
                && w < mf
                && mf < m
                && m < c
        );
        // никаких внешних адресов
        assert!(!OVERLAY_HTML.contains("http://") && !OVERLAY_HTML.contains("https://"));
    }
}
