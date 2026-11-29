//! Сцены для оверлея: проверка того, что прислало окно программы, и сборка JSON для страницы.
//!
//! Окно программы пока само хранит сцены (раздел «Оверлей») и после «Сохранить» передаёт их сюда.
//! Rust им не доверяет вслепую: лишнее выбрасывается, числа ставятся в допустимые пределы, размеры
//! ограничены. Содержимое настроек виджета (`c`) отдаётся странице как есть — точную проверку
//! каждого поля делает `wstyle.js` (`SAW.clean`), та же, что и в окне программы.
//! В оверлей попадают «Чат», «Плеер», «Цель донатов», «Счётчик зрителей», «Часы», «Свой текст»
//! и «Алерты Twitch»: остальные виджеты появятся в следующих пунктах плана.
use serde_json::Value;

use super::hub::Scene;

pub const MAX_SCENES: usize = 50;
pub const MAX_LAYERS: usize = 80;
/// Настройки одного виджета больше этого размера отбрасываются (у чата они занимают килобайты).
const MAX_SETTINGS_BYTES: usize = 100_000;
/// Виды виджетов, которые умеет рисовать оверлей (названия — как в `CAT` в app.js).
pub const KINDS: [&str; 10] = [
    "Чат",
    "Плеер",
    "Цель донатов",
    "Счётчик зрителей",
    "Часы",
    "Свой текст",
    "Алерты Twitch",
    "Медиа из сценариев",
    "Аукцион",
    "Колесо",
];

/// Ссылка сцены: латиница, цифры и дефис (так её строит `slugFor` в app.js).
pub fn slug_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn num(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64).filter(|n| n.is_finite())
}

fn clamp(n: f64, lo: f64, hi: f64) -> f64 {
    n.max(lo).min(hi)
}

/// Число в JSON без показателя степени (`Display` у f64 его и не использует).
fn json_num(n: f64) -> String {
    let r = (n * 1000.0).round() / 1000.0;
    format!("{}", if r == 0.0 { 0.0 } else { r })
}

fn layer_json(layer: &Value) -> Option<String> {
    let kind = layer
        .get("k")
        .and_then(Value::as_str)
        .filter(|k| KINDS.contains(k))?;
    if layer.get("off").and_then(Value::as_bool).unwrap_or(false) {
        return None;
    }
    let x = clamp(num(layer.get("x"))?, 0.0, 100.0);
    let y = clamp(num(layer.get("y"))?, 0.0, 100.0);
    let w = clamp(num(layer.get("w"))?, 0.0, 100.0);
    let h = clamp(num(layer.get("h"))?, 0.0, 100.0);
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let o = clamp(num(layer.get("o")).unwrap_or(100.0), 0.0, 100.0);
    let settings = match layer.get("c") {
        Some(c) if c.as_object().is_some() && c.to_string().len() <= MAX_SETTINGS_BYTES => {
            c.to_string()
        }
        _ => "{}".to_string(),
    };
    // `th: false` — виджет не следует общему стилю; по умолчанию следует (поле не пишем)
    let th = if layer.get("th").and_then(Value::as_bool).unwrap_or(true) {
        ""
    } else {
        ",\"th\":false"
    };
    Some(format!(
        "{{\"k\":{},\"x\":{},\"y\":{},\"w\":{},\"h\":{},\"o\":{}{},\"c\":{}}}",
        Value::String(kind.to_string()),
        json_num(x),
        json_num(y),
        json_num(w),
        json_num(h),
        json_num(o),
        th,
        settings
    ))
}

/// Проверяет список сцен от окна программы и готовит JSON для каждой.
/// Ошибка — понятная пользователю строка.
pub fn parse_scenes(v: &Value) -> Result<Vec<Scene>, String> {
    let arr = v
        .as_array()
        .ok_or_else(|| "Сцены пришли в неверном виде — оверлей не обновлён.".to_string())?;
    if arr.len() > MAX_SCENES {
        return Err(format!(
            "Слишком много сцен: можно не больше {}.",
            MAX_SCENES
        ));
    }
    let mut out: Vec<Scene> = Vec::with_capacity(arr.len());
    for item in arr {
        let slug = item.get("slug").and_then(Value::as_str).unwrap_or("");
        if !slug_ok(slug) {
            return Err("У одной из сцен неверное имя в ссылке — оверлей не обновлён.".to_string());
        }
        if out.iter().any(|s| s.slug == slug) {
            return Err(format!(
                "Две сцены получили одинаковую ссылку «{}» — оверлей не обновлён.",
                slug
            ));
        }
        let res = item.get("res");
        let rw = clamp(
            num(res.and_then(|r| r.get("w"))).unwrap_or(1920.0),
            320.0,
            7680.0,
        )
        .round();
        let rh = clamp(
            num(res.and_then(|r| r.get("h"))).unwrap_or(1080.0),
            320.0,
            7680.0,
        )
        .round();
        let layers: Vec<String> = item
            .get("layers")
            .and_then(Value::as_array)
            .map(|a| a.iter().take(MAX_LAYERS).filter_map(layer_json).collect())
            .unwrap_or_default();
        // общий стиль виджетов: плоский объект настроек оформления; точную проверку делает `wtheme.js` (`SAW.theme.clean`)
        let theme = match item.get("theme") {
            Some(t) if t.as_object().is_some() && t.to_string().len() <= MAX_SETTINGS_BYTES => {
                t.to_string()
            }
            _ => "{}".to_string(),
        };
        let json = format!(
            "{{\"slug\":{},\"w\":{},\"h\":{},\"theme\":{},\"layers\":[{}]}}",
            Value::String(slug.to_string()),
            rw as u32,
            rh as u32,
            theme,
            layers.join(",")
        );
        out.push(Scene {
            slug: slug.to_string(),
            json,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Result<Vec<Scene>, String> {
        parse_scenes(&serde_json::from_str::<Value>(s).unwrap())
    }

    #[test]
    fn passes_theme_and_follow_flag() {
        let scenes = parse(
            r##"[{"slug":"a","theme":{"bxR":28,"fxBlobOn":true},"layers":[
                {"k":"Чат","x":0,"y":0,"w":10,"h":10,"th":false,"c":{}},
                {"k":"Плеер","x":0,"y":0,"w":10,"h":10,"c":{}}]},
              {"slug":"b","theme":[1,2],"layers":[]}]"##,
        )
        .unwrap();
        let a: Value = serde_json::from_str(&scenes[0].json).unwrap();
        assert_eq!(a["theme"]["bxR"].as_f64(), Some(28.0));
        assert_eq!(a["layers"][0]["th"].as_bool(), Some(false));
        assert!(
            a["layers"][1].get("th").is_none(),
            "по умолчанию виджет следует общему стилю"
        );
        let b: Value = serde_json::from_str(&scenes[1].json).unwrap();
        assert!(
            b["theme"].as_object().unwrap().is_empty(),
            "не объект — пустой общий стиль"
        );
    }

    #[test]
    fn keeps_only_visible_known_layers_in_order() {
        let scenes = parse(
            r##"[{"slug":"osnovnoy","name":"Основной","res":{"w":1280,"h":720},"layers":[
                {"k":"Донаты","x":2,"y":78,"w":32,"h":18,"o":100,"off":false,"c":{}},
                {"k":"Плеер","x":2,"y":90,"w":32,"h":8,"o":100,"off":false,"c":{"tFs":30}},
                {"k":"Чат","x":2,"y":5,"w":24,"h":50,"o":80,"off":false,"c":{"fs":22}},
                {"k":"Чат","x":50,"y":5,"w":24,"h":50,"o":100,"off":true,"c":{}},
                {"k":"Чат","x":60,"y":10,"w":20,"h":30,"c":{"ac":"#ff0000"}}]}]"##,
        )
        .unwrap();
        assert_eq!(scenes.len(), 1);
        assert_eq!(scenes[0].slug, "osnovnoy");
        let v: Value = serde_json::from_str(&scenes[0].json).unwrap();
        assert_eq!(v.get("w").and_then(Value::as_f64), Some(1280.0));
        assert_eq!(v.get("h").and_then(Value::as_f64), Some(720.0));
        let layers = v.get("layers").and_then(Value::as_array).unwrap();
        assert_eq!(
            layers.len(),
            3,
            "только видимые слои чата и плеера; «Донаты» пока не рисуются"
        );
        assert_eq!(layers[0].get("k").and_then(Value::as_str), Some("Плеер"));
        assert_eq!(
            layers[0]
                .get("c")
                .and_then(|c| c.get("tFs"))
                .and_then(Value::as_f64),
            Some(30.0)
        );
        assert_eq!(layers[1].get("k").and_then(Value::as_str), Some("Чат"));
        assert_eq!(layers[1].get("x").and_then(Value::as_f64), Some(2.0));
        assert_eq!(layers[1].get("o").and_then(Value::as_f64), Some(80.0));
        assert_eq!(
            layers[1]
                .get("c")
                .and_then(|c| c.get("fs"))
                .and_then(Value::as_f64),
            Some(22.0)
        );
        assert_eq!(
            layers[2].get("o").and_then(Value::as_f64),
            Some(100.0),
            "прозрачность по умолчанию 100"
        );
    }

    #[test]
    fn numbers_are_clamped_and_broken_layers_dropped() {
        let scenes = parse(
            r##"[{"slug":"a","res":{"w":99999,"h":1},"layers":[
                {"k":"Чат","x":-50,"y":150,"w":500,"h":10,"o":900,"c":{}},
                {"k":"Чат","x":"текст","y":1,"w":1,"h":1,"c":{}},
                {"k":"Чат","x":1,"y":1,"w":0,"h":10,"c":{}},
                {"k":"Чат","x":1,"y":1,"w":10,"h":10,"c":[1,2,3]}]}]"##,
        )
        .unwrap();
        let v: Value = serde_json::from_str(&scenes[0].json).unwrap();
        assert_eq!(v.get("w").and_then(Value::as_f64), Some(7680.0));
        assert_eq!(v.get("h").and_then(Value::as_f64), Some(320.0));
        let layers = v.get("layers").and_then(Value::as_array).unwrap();
        assert_eq!(
            layers.len(),
            2,
            "слой с текстом вместо числа и слой нулевой ширины отброшены"
        );
        assert_eq!(layers[0].get("x").and_then(Value::as_f64), Some(0.0));
        assert_eq!(layers[0].get("y").and_then(Value::as_f64), Some(100.0));
        assert_eq!(layers[0].get("w").and_then(Value::as_f64), Some(100.0));
        assert_eq!(layers[0].get("o").and_then(Value::as_f64), Some(100.0));
        // настройки не в виде объекта заменяются пустыми
        assert_eq!(
            layers[1]
                .get("c")
                .and_then(|c| c.as_object())
                .map(|m| m.len()),
            Some(0)
        );
    }

    #[test]
    fn missing_resolution_means_full_hd_and_missing_layers_mean_empty_scene() {
        let scenes = parse(r##"[{"slug":"a"}]"##).unwrap();
        let v: Value = serde_json::from_str(&scenes[0].json).unwrap();
        assert_eq!(v.get("w").and_then(Value::as_f64), Some(1920.0));
        assert_eq!(v.get("h").and_then(Value::as_f64), Some(1080.0));
        assert_eq!(
            v.get("layers").and_then(Value::as_array).map(|a| a.len()),
            Some(0)
        );
    }

    #[test]
    fn oversized_settings_are_replaced_with_empty() {
        let big = "a".repeat(MAX_SETTINGS_BYTES + 10);
        let src = format!(
            r##"[{{"slug":"a","layers":[{{"k":"Чат","x":1,"y":1,"w":10,"h":10,"c":{{"blockNames":"{}"}}}}]}}]"##,
            big
        );
        let scenes = parse(&src).unwrap();
        assert!(scenes[0].json.len() < 1000);
    }

    #[test]
    fn bad_input_gives_clear_errors() {
        assert!(parse(r##"{"slug":"a"}"##)
            .unwrap_err()
            .contains("неверном виде"));
        assert!(parse(r##"[{"slug":"../x"}]"##)
            .unwrap_err()
            .contains("имя в ссылке"));
        assert!(parse(r##"[{"slug":""}]"##)
            .unwrap_err()
            .contains("имя в ссылке"));
        assert!(parse(r##"[{"slug":"Chat"}]"##)
            .unwrap_err()
            .contains("имя в ссылке"));
        assert!(parse(r##"[{}]"##).unwrap_err().contains("имя в ссылке"));
        assert!(parse(r##"[{"slug":"a"},{"slug":"a"}]"##)
            .unwrap_err()
            .contains("одинаковую"));
        let many = format!(
            "[{}]",
            (0..MAX_SCENES + 1)
                .map(|i| format!("{{\"slug\":\"s{}\"}}", i))
                .collect::<Vec<_>>()
                .join(",")
        );
        assert!(parse(&many).unwrap_err().contains("Слишком много"));
    }

    #[test]
    fn layer_count_is_limited() {
        let layers = (0..MAX_LAYERS + 20)
            .map(|_| r##"{"k":"Чат","x":1,"y":1,"w":10,"h":10,"c":{}}"##)
            .collect::<Vec<_>>()
            .join(",");
        let scenes = parse(&format!(r##"[{{"slug":"a","layers":[{}]}}]"##, layers)).unwrap();
        let v: Value = serde_json::from_str(&scenes[0].json).unwrap();
        assert_eq!(
            v.get("layers").and_then(Value::as_array).map(|a| a.len()),
            Some(MAX_LAYERS)
        );
    }

    #[test]
    fn slug_rules() {
        assert!(slug_ok("osnovnoy") && slug_ok("scene-2") && slug_ok("a"));
        assert!(
            !slug_ok("") && !slug_ok("A") && !slug_ok("a b") && !slug_ok("a/b") && !slug_ok("чат")
        );
        assert!(!slug_ok(&"a".repeat(65)));
    }

    #[test]
    fn numbers_never_use_exponent_or_negative_zero() {
        assert_eq!(json_num(0.0), "0");
        assert_eq!(json_num(-0.0), "0");
        assert_eq!(json_num(12.5), "12.5");
        assert_eq!(json_num(0.0000001), "0");
        assert_eq!(json_num(33.3333333), "33.333");
    }

    #[test]
    fn clock_and_text_layers_are_kept_with_their_settings() {
        let scenes = parse(
            r##"[{"slug":"osnovnoy","layers":[
                {"k":"Часы","x":10,"y":10,"w":12,"h":8,"c":{"sec":true,"h24":false}},
                {"k":"Свой текст","x":20,"y":20,"w":24,"h":8,"c":{"txt":"Привет, стрим!"}}]}]"##,
        )
        .unwrap();
        let v: Value = serde_json::from_str(&scenes[0].json).unwrap();
        let layers = v.get("layers").and_then(Value::as_array).unwrap();
        assert_eq!(layers.len(), 2);
        assert_eq!(layers[0].get("k").and_then(Value::as_str), Some("Часы"));
        assert_eq!(
            layers[0].get("c").and_then(|c| c.get("sec")),
            Some(&Value::Bool(true))
        );
        assert_eq!(
            layers[1].get("k").and_then(Value::as_str),
            Some("Свой текст")
        );
        assert_eq!(
            layers[1]
                .get("c")
                .and_then(|c| c.get("txt"))
                .and_then(Value::as_str),
            Some("Привет, стрим!")
        );
    }

    #[test]
    fn goal_layer_is_kept_with_its_settings() {
        let scenes = parse(
            r##"[{"slug":"osnovnoy","name":"Основной","res":{"w":1920,"h":1080},"layers":[
                {"k":"Цель донатов","x":30,"y":4,"w":40,"h":12,"o":100,"off":false,"c":{"kind":"ring","fc":"#00ff00"}},
                {"k":"Цель донатов","x":0,"y":0,"w":10,"h":10,"o":100,"off":true,"c":{}}]}]"##,
        )
        .unwrap();
        let v: Value = serde_json::from_str(&scenes[0].json).unwrap();
        let layers = v.get("layers").and_then(Value::as_array).unwrap();
        assert_eq!(
            layers.len(),
            1,
            "выключенный слой цели в оверлей не попадает"
        );
        assert_eq!(
            layers[0].get("k").and_then(Value::as_str),
            Some("Цель донатов")
        );
        assert_eq!(
            layers[0]
                .get("c")
                .and_then(|c| c.get("kind"))
                .and_then(Value::as_str),
            Some("ring")
        );
    }
}
