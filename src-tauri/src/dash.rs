//! Раскладка «Окна стримера»: порядок блоков, их ширина, какие блоки убраны и (с этапа 3) дерево панелей.
//!
//! Дерево (`tree`) — то, что рисует `frontend/js/layout.js`: узел-разделитель `{t:"s", d:"row"|"col", c:[…], z:[доли]}`
//! или лист `{t:"l", tabs:[…], a:"открытая вкладка"}`. Старые поля `order/span/hidden` остаются: если дерева в файле нет
//! (файл из прежних версий) или оно испорчено, интерфейс строит его из них. Испорченное дерево не ломает чтение остального.
//!
//! Хранится в файле `layout.json` в папке данных приложения (рядом с `settings.json`), а не в
//! `localStorage` окна: так раскладка переживает переустановку и одинакова при любом запуске.
//! Всё, что приходит из интерфейса, проходит `sanitize`: неизвестные блоки отбрасываются, ширина
//! приводится к допустимой, недостающие блоки добавляются в конец — испорченный файл не сломает окно.
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config;

/// Имя файла раскладки внутри папки данных.
pub const LAYOUT_FILE: &str = "layout.json";
/// Все блоки окна стримера — в порядке по умолчанию (совпадает с `data-id` в `index.html`).
pub const BLOCKS: [&str; 9] = ["stats", "player", "alerts", "auction", "chat", "events", "mixer", "systems", "scenes"];
/// Допустимая ширина блока в колонках (из шести): те же значения, что у кнопок «−» и «+».
pub const SPANS: [u8; 4] = [2, 3, 4, 6];

fn default_span(id: &str) -> u8 {
    if id == "stats" {
        6
    } else {
        3
    }
}

/// Предел вложенности и числа детей: защита от испорченного или вручную раздутого файла.
const MAX_DEPTH: usize = 12;
const MAX_KIDS: usize = 12;

/// Узел дерева панелей.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum Node {
    /// Панель: один блок или несколько вкладками; `a` — открытая вкладка.
    #[serde(rename = "l")]
    Leaf { tabs: Vec<String>, a: String },
    /// Разделитель: `d` — `"row"` (дети рядом) или `"col"` (друг под другом); `z` — доли детей, в сумме 1.
    #[serde(rename = "s")]
    Split { d: String, c: Vec<Node>, z: Vec<f64> },
}

impl Node {
    /// Разбор дерева из произвольного JSON. Неизвестные блоки, повторы и неверные узлы отбрасываются,
    /// порядок наводится (`tidy`). Совсем негодное — `None`.
    pub fn from_value(v: &Value) -> Option<Node> {
        // Проверяем глубину всего входного дерева до очистки: иначе слишком глубокая
        // ветка могла быть отброшена парсером, а повреждённое дерево принято частично.
        fn within_depth(v: &Value, depth: usize) -> bool {
            if depth > MAX_DEPTH {
                return false;
            }
            if v.get("t").and_then(Value::as_str) == Some("s") {
                if let Some(children) = v.get("c").and_then(Value::as_array) {
                    return children.iter().all(|child| within_depth(child, depth + 1));
                }
            }
            true
        }
        if !within_depth(v, 0) {
            return None;
        }
        let mut seen: HashSet<String> = HashSet::new();
        Node::parse(v, 0, &mut seen)?.tidy()
    }

    fn parse(v: &Value, depth: usize, seen: &mut HashSet<String>) -> Option<Node> {
        if depth > MAX_DEPTH {
            return None;
        }
        let o = v.as_object()?;
        match o.get("t")?.as_str()? {
            "l" => {
                let mut tabs: Vec<String> = Vec::new();
                for id in o.get("tabs")?.as_array()?.iter().filter_map(|x| x.as_str()) {
                    if known(id) && !seen.contains(id) {
                        seen.insert(id.to_string());
                        tabs.push(id.to_string());
                    }
                }
                let a = o.get("a").and_then(|x| x.as_str()).filter(|a| tabs.iter().any(|t| t.as_str() == *a)).map(|a| a.to_string());
                let a = a.or_else(|| tabs.first().cloned())?;
                Some(Node::Leaf { tabs, a })
            }
            "s" => {
                let d = if o.get("d").and_then(|x| x.as_str()) == Some("row") { "row" } else { "col" };
                let zs = o.get("z").and_then(|x| x.as_array());
                let mut c: Vec<Node> = Vec::new();
                let mut z: Vec<f64> = Vec::new();
                for (i, k) in o.get("c")?.as_array()?.iter().take(MAX_KIDS).enumerate() {
                    if let Some(n) = Node::parse(k, depth + 1, seen) {
                        let w = zs.and_then(|a| a.get(i)).and_then(|x| x.as_f64()).filter(|w| *w > 0.0 && w.is_finite()).unwrap_or(1.0);
                        c.push(n);
                        z.push(w);
                    }
                }
                if c.is_empty() {
                    None
                } else {
                    Some(Node::Split { d: d.to_string(), c, z })
                }
            }
            _ => None,
        }
    }

    /// Наводит порядок (то же, что `tidy` в `layout.js`): пустые панели исчезают и отдают долю предыдущему соседу
    /// (первая — следующему), разделитель с одним ребёнком заменяется ребёнком, вложенный разделитель того же
    /// направления вливается в родителя, доли приводятся к сумме 1.
    pub fn tidy(self) -> Option<Node> {
        match self {
            Node::Leaf { tabs, a } => {
                let mut seen: HashSet<String> = HashSet::new();
                let tabs: Vec<String> = tabs.into_iter().filter(|t| seen.insert(t.clone())).collect();
                if tabs.is_empty() {
                    return None;
                }
                let a = if tabs.contains(&a) { a } else { tabs[0].clone() };
                Some(Node::Leaf { tabs, a })
            }
            Node::Split { d, c, z } => {
                let n = c.len();
                let z_ok = z.len() == n;
                let mut out_c: Vec<Node> = Vec::new();
                let mut out_z: Vec<f64> = Vec::new();
                let mut lost = 0.0_f64;
                for (i, k) in c.into_iter().enumerate() {
                    let mut w = if z_ok && z[i] > 0.0 && z[i].is_finite() { z[i] } else { 1.0 / n as f64 };
                    match k.tidy() {
                        None => match out_z.last_mut() {
                            Some(last) => *last += w,
                            None => lost += w,
                        },
                        Some(t) => {
                            w += lost;
                            lost = 0.0;
                            let same = matches!(&t, Node::Split { d: d2, .. } if *d2 == d);
                            if same {
                                if let Node::Split { c: c2, z: z2, .. } = t {
                                    for (cc, zz) in c2.into_iter().zip(z2) {
                                        out_c.push(cc);
                                        out_z.push(w * zz);
                                    }
                                }
                            } else {
                                out_c.push(t);
                                out_z.push(w);
                            }
                        }
                    }
                }
                match out_c.len() {
                    0 => None,
                    1 => out_c.pop(),
                    _ => {
                        let sum: f64 = out_z.iter().sum();
                        Some(Node::Split { d, c: out_c, z: out_z.into_iter().map(|v| v / sum).collect() })
                    }
                }
            }
        }
    }

    /// Выкидывает из дерева блоки из списка (убранные блоки в дереве быть не должны) и наводит порядок.
    pub fn without(self, hidden: &[String]) -> Option<Node> {
        fn strip(n: &mut Node, hidden: &[String]) {
            match n {
                Node::Leaf { tabs, .. } => tabs.retain(|t| !hidden.contains(t)),
                Node::Split { c, .. } => c.iter_mut().for_each(|k| strip(k, hidden)),
            }
        }
        let mut n = self;
        strip(&mut n, hidden);
        n.tidy()
    }

    /// Все блоки дерева слева направо, сверху вниз.
    pub fn ids(&self) -> Vec<String> {
        match self {
            Node::Leaf { tabs, .. } => tabs.clone(),
            Node::Split { c, .. } => c.iter().flat_map(|k| k.ids()).collect(),
        }
    }
}

/// Дерево из файла читается мягко: испорченное превращается в `None`, а не в ошибку чтения всего файла.
fn lenient_tree<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Node>, D::Error> {
    let v = Value::deserialize(d)?;
    Ok(Node::from_value(&v))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DashLayout {
    /// Порядок блоков сверху вниз, слева направо.
    pub order: Vec<String>,
    /// Ширина каждого блока в колонках.
    pub span: BTreeMap<String, u8>,
    /// Блоки, убранные с экрана (возвращаются кнопкой «Блоки»).
    pub hidden: Vec<String>,
    /// Дерево панелей (этап 3). Нет в файлах прежних версий; тогда интерфейс строит его из `order/span/hidden`.
    /// Убранных блоков в дереве нет. Если какого-то видимого блока в дереве не хватает, интерфейс добавляет его сам.
    #[serde(deserialize_with = "lenient_tree", skip_serializing_if = "Option::is_none")]
    pub tree: Option<Node>,
}

impl Default for DashLayout {
    fn default() -> Self {
        DashLayout {
            order: BLOCKS.iter().map(|b| b.to_string()).collect(),
            span: BLOCKS.iter().map(|b| (b.to_string(), default_span(b))).collect(),
            hidden: Vec::new(),
            tree: None,
        }
    }
}

fn known(id: &str) -> bool {
    BLOCKS.contains(&id)
}

impl DashLayout {
    /// Приводит раскладку к допустимому виду. Результат всегда полный и без повторов.
    pub fn sanitize(self) -> DashLayout {
        let mut order: Vec<String> = Vec::new();
        for id in self.order {
            if known(&id) && !order.contains(&id) {
                order.push(id);
            }
        }
        for id in BLOCKS {
            if !order.iter().any(|o| o == id) {
                order.push(id.to_string());
            }
        }
        let span = BLOCKS
            .iter()
            .map(|id| {
                let want = self.span.get(*id).copied().unwrap_or(0);
                let ok = if SPANS.contains(&want) { want } else { default_span(id) };
                (id.to_string(), ok)
            })
            .collect();
        let mut hidden: Vec<String> = Vec::new();
        for id in self.hidden {
            if known(&id) && !hidden.contains(&id) {
                hidden.push(id);
            }
        }
        let tree = self.tree.and_then(|t| t.without(&hidden));
        DashLayout { order, span, hidden, tree }
    }

    /// Разбор того, что прислал интерфейс (`{order, span, hidden, tree}`). Лишнее и неверного типа
    /// пропускается; не объект — ошибка.
    pub fn from_value(v: &Value) -> Result<DashLayout, String> {
        let obj = v.as_object().ok_or("Раскладка должна быть объектом")?;
        let strings = |key: &str| -> Vec<String> {
            obj.get(key)
                .and_then(|x| x.as_array())
                .map(|a| a.iter().filter_map(|s| s.as_str().map(|s| s.to_string())).collect())
                .unwrap_or_default()
        };
        let span: BTreeMap<String, u8> = obj
            .get("span")
            .and_then(|x| x.as_object())
            .map(|m| {
                m.iter()
                    .filter_map(|(k, n)| n.as_u64().filter(|n| *n <= 255).map(|n| (k.clone(), n as u8)))
                    .collect()
            })
            .unwrap_or_default();
        let tree = obj.get("tree").and_then(Node::from_value);
        Ok(DashLayout { order: strings("order"), span, hidden: strings("hidden"), tree }.sanitize())
    }
}

/// Читает раскладку. Второе значение — был ли файл на диске (интерфейс по нему решает,
/// переносить ли старую раскладку из `localStorage`).
pub fn load(dir: &Path) -> (DashLayout, bool) {
    let saved = dir.join(LAYOUT_FILE).exists();
    let layout: DashLayout = config::load_json(dir, LAYOUT_FILE);
    (layout.sanitize(), saved)
}

pub fn save(dir: &Path, layout: &DashLayout) -> Result<(), String> {
    config::save_json(dir, LAYOUT_FILE, layout)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sa-dash-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn default_has_every_block_once_and_stats_is_wide() {
        let d = DashLayout::default();
        assert_eq!(d.order.len(), BLOCKS.len());
        assert_eq!(d.span["stats"], 6);
        assert_eq!(d.span["chat"], 3);
        assert!(d.hidden.is_empty());
        assert_eq!(d.clone().sanitize(), d);
    }

    #[test]
    fn sanitize_drops_unknown_and_repeats_and_appends_missing() {
        let l = DashLayout {
            order: vec!["chat".into(), "evil".into(), "chat".into(), "mixer".into()],
            span: BTreeMap::new(),
            hidden: vec!["mixer".into(), "mixer".into(), "nope".into()],
            tree: None,
        }
        .sanitize();
        assert_eq!(&l.order[..2], &["chat".to_string(), "mixer".to_string()]);
        assert_eq!(l.order.len(), BLOCKS.len());
        assert_eq!(l.hidden, vec!["mixer".to_string()]);
    }

    #[test]
    fn sanitize_fixes_bad_widths() {
        let mut span = BTreeMap::new();
        span.insert("chat".to_string(), 5u8); // нет такой ширины
        span.insert("stats".to_string(), 2u8);
        span.insert("hack".to_string(), 3u8);
        let l = DashLayout { order: vec![], span, hidden: vec![], tree: None }.sanitize();
        assert_eq!(l.span["chat"], 3);
        assert_eq!(l.span["stats"], 2);
        assert!(!l.span.contains_key("hack"));
    }

    #[test]
    fn from_value_accepts_the_interface_format_and_ignores_junk() {
        let v = json!({"order":["events","chat",7,null],"span":{"chat":4,"events":"6","stats":300},"hidden":["scenes",1],"extra":1});
        let l = DashLayout::from_value(&v).unwrap();
        assert_eq!(&l.order[..2], &["events".to_string(), "chat".to_string()]);
        assert_eq!(l.span["chat"], 4);
        assert_eq!(l.span["events"], 3);
        assert_eq!(l.span["stats"], 6);
        assert_eq!(l.hidden, vec!["scenes".to_string()]);
        assert!(DashLayout::from_value(&json!([1, 2])).is_err());
        assert_eq!(DashLayout::from_value(&json!({})).unwrap(), DashLayout::default());
    }

    #[test]
    fn save_then_load_round_trip_and_saved_flag() {
        let dir = temp_dir("rt");
        let (first, saved) = load(&dir);
        assert!(!saved);
        assert_eq!(first, DashLayout::default());
        let mut l = DashLayout::default();
        l.order.swap(0, 4);
        l.hidden.push("mixer".into());
        l.span.insert("chat".into(), 6);
        save(&dir, &l).unwrap();
        let (back, saved) = load(&dir);
        assert!(saved);
        assert_eq!(back, l);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn broken_file_is_kept_aside_and_defaults_are_used() {
        let dir = temp_dir("broken");
        std::fs::write(dir.join(LAYOUT_FILE), "{ не json").unwrap();
        let (l, _) = load(&dir);
        assert_eq!(l, DashLayout::default());
        assert!(std::fs::read_dir(&dir).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().contains("broken")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hand_edited_file_with_junk_is_repaired_on_load() {
        let dir = temp_dir("junk");
        std::fs::write(dir.join(LAYOUT_FILE), r#"{"order":["chat","zzz"],"span":{"chat":9},"hidden":["zzz"]}"#).unwrap();
        let (l, saved) = load(&dir);
        assert!(saved);
        assert_eq!(l.order[0], "chat");
        assert_eq!(l.span["chat"], 3);
        assert!(l.hidden.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn leaf(ids: &[&str]) -> Node {
        Node::Leaf { tabs: ids.iter().map(|s| s.to_string()).collect(), a: ids[0].to_string() }
    }
    fn split(d: &str, c: Vec<Node>, z: Vec<f64>) -> Node {
        Node::Split { d: d.to_string(), c, z }
    }
    fn sample_tree() -> Node {
        split(
            "col",
            vec![
                leaf(&["stats"]),
                split("row", vec![leaf(&["player"]), split("col", vec![leaf(&["alerts"]), leaf(&["auction"])], vec![0.5, 0.5])], vec![0.5, 0.5]),
                split("row", vec![Node::Leaf { tabs: vec!["chat".into(), "events".into()], a: "events".into() }, leaf(&["mixer"])], vec![0.6, 0.4]),
            ],
            vec![0.2, 0.4, 0.4],
        )
    }
    fn near(a: &[f64], b: &[f64]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9)
    }

    #[test]
    fn tree_survives_save_and_load_unchanged() {
        let dir = temp_dir("tree-rt");
        let mut l = DashLayout::default();
        l.hidden = vec!["scenes".into()];
        l.tree = Some(sample_tree());
        save(&dir, &l).unwrap();
        let text = std::fs::read_to_string(dir.join(LAYOUT_FILE)).unwrap();
        assert!(text.contains("\"tree\""), "{}", text);
        let (back, saved) = load(&dir);
        assert!(saved);
        assert_eq!(back, l.sanitize());
        assert_eq!(back.tree.unwrap().ids(), vec!["stats", "player", "alerts", "auction", "chat", "events", "mixer"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_file_without_tree_loads_with_no_tree() {
        let dir = temp_dir("tree-old");
        std::fs::write(dir.join(LAYOUT_FILE), r#"{"order":["chat","stats"],"span":{"chat":4},"hidden":["scenes"]}"#).unwrap();
        let (l, saved) = load(&dir);
        assert!(saved);
        assert!(l.tree.is_none());
        assert_eq!(l.order[0], "chat");
        assert_eq!(l.span["chat"], 4);
        assert_eq!(l.hidden, vec!["scenes".to_string()]);
        // без дерева файл остаётся в старом виде: поля tree в нём нет
        let out = serde_json::to_string(&l).unwrap();
        assert!(!out.contains("tree"), "{}", out);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn broken_tree_does_not_break_the_rest_of_the_file() {
        let dir = temp_dir("tree-bad");
        std::fs::write(dir.join(LAYOUT_FILE), r#"{"order":["events","chat"],"span":{"chat":6},"hidden":[],"tree":{"t":"zzz","c":5}}"#).unwrap();
        let (l, _) = load(&dir);
        assert!(l.tree.is_none());
        assert_eq!(l.order[0], "events");
        assert_eq!(l.span["chat"], 6);
        assert!(!std::fs::read_dir(&dir).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().contains("broken")), "файл не должен считаться сломанным");
        std::fs::write(dir.join(LAYOUT_FILE), r#"{"order":["chat"],"tree":"мусор"}"#).unwrap();
        assert!(load(&dir).0.tree.is_none());
        std::fs::write(dir.join(LAYOUT_FILE), r#"{"order":["chat"],"tree":[1,2,3]}"#).unwrap();
        assert!(load(&dir).0.tree.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tree_from_value_drops_unknown_repeats_and_fixes_active_tab_and_shares() {
        let v = json!({"t":"s","d":"row","z":[1,"x",-3,2],"c":[
            {"t":"l","tabs":["chat","evil","chat",5],"a":"nope"},
            {"t":"l","tabs":["mixer"]},
            {"t":"l","tabs":[]},
            {"t":"l","tabs":["chat","systems"],"a":"systems"},
            7, null]});
        let t = Node::from_value(&v).unwrap();
        match &t {
            Node::Split { d, c, z } => {
                assert_eq!(d, "row");
                assert_eq!(c.len(), 3, "лист без блоков исчез, 'chat' из второго листа убран как повтор, но 'systems' остался");
                assert!(near(&[z.iter().sum::<f64>()], &[1.0]));
                assert_eq!(c[0], Node::Leaf { tabs: vec!["chat".into()], a: "chat".into() });
                assert_eq!(c[2], Node::Leaf { tabs: vec!["systems".into()], a: "systems".into() });
            }
            _ => panic!("ожидался разделитель"),
        }
        assert_eq!(t.ids(), vec!["chat", "mixer", "systems"]);
        assert!(Node::from_value(&json!({"t":"l","tabs":["evil"]})).is_none());
        assert!(Node::from_value(&json!({"t":"s","c":[]})).is_none());
        assert!(Node::from_value(&json!(null)).is_none());
    }

    #[test]
    fn tidy_collapses_flattens_and_gives_freed_share_to_previous_neighbour() {
        // c[a, c[b, c]] → вложенный «col» вливается в родителя
        let t = split("col", vec![leaf(&["stats"]), split("col", vec![leaf(&["chat"]), leaf(&["events"])], vec![0.5, 0.5])], vec![0.4, 0.6]).tidy().unwrap();
        match &t {
            Node::Split { c, z, .. } => {
                assert_eq!(c.len(), 3);
                assert!(near(z, &[0.4, 0.3, 0.3]), "{:?}", z);
            }
            _ => panic!(),
        }
        // пустая панель отдаёт долю предыдущему, а если она первая — следующему
        let t = split("row", vec![leaf(&["chat"]), Node::Leaf { tabs: vec![], a: String::new() }, leaf(&["events"])], vec![0.5, 0.25, 0.25]).tidy().unwrap();
        match &t {
            Node::Split { z, .. } => assert!(near(z, &[0.75, 0.25]), "{:?}", z),
            _ => panic!(),
        }
        let t = split("row", vec![Node::Leaf { tabs: vec![], a: String::new() }, leaf(&["chat"]), leaf(&["events"])], vec![0.25, 0.25, 0.5]).tidy().unwrap();
        match &t {
            Node::Split { z, .. } => assert!(near(z, &[0.5, 0.5]), "{:?}", z),
            _ => panic!(),
        }
        // разделитель с одним ребёнком — это сам ребёнок
        assert_eq!(split("col", vec![leaf(&["chat"])], vec![1.0]).tidy().unwrap(), leaf(&["chat"]));
    }

    #[test]
    fn hidden_blocks_are_removed_from_the_tree_on_sanitize() {
        let l = DashLayout { hidden: vec!["player".into(), "chat".into()], tree: Some(sample_tree()), ..DashLayout::default() }.sanitize();
        let ids = l.tree.unwrap().ids();
        assert!(!ids.contains(&"player".to_string()) && !ids.contains(&"chat".to_string()), "{:?}", ids);
        assert!(ids.contains(&"events".to_string()));
        // всё убрано — дерева нет
        let l = DashLayout { hidden: BLOCKS.iter().map(|b| b.to_string()).collect(), tree: Some(sample_tree()), ..DashLayout::default() }.sanitize();
        assert!(l.tree.is_none());
    }

    #[test]
    fn from_value_reads_interface_tree_and_too_deep_tree_is_refused() {
        let v = json!({"order":[],"span":{},"hidden":["scenes"],"tree":{"t":"s","d":"col","z":[0.5,0.5],"c":[{"t":"l","tabs":["stats"],"a":"stats"},{"t":"l","tabs":["chat","events"],"a":"events"}]}});
        let l = DashLayout::from_value(&v).unwrap();
        assert_eq!(l.tree.as_ref().unwrap().ids(), vec!["stats", "chat", "events"]);
        assert_eq!(l.hidden, vec!["scenes".to_string()]);
        let mut deep = json!({"t":"l","tabs":["chat"],"a":"chat"});
        for i in 0..40 {
            deep = json!({"t":"s","d": if i % 2 == 0 {"row"} else {"col"},"z":[1,1],"c":[deep, {"t":"l","tabs":["events"]}]});
        }
        assert!(Node::from_value(&deep).is_none());
    }
}
