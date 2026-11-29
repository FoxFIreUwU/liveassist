use std::fmt;
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Map(pub Vec<(String, Value)>);
impl Map {
    pub fn new() -> Map { Map(Vec::new()) }
    pub fn insert(&mut self, k: &str, v: Value) {
        if let Some(e) = self.0.iter_mut().find(|e| e.0 == k) { e.1 = v } else { self.0.push((k.to_string(), v)) }
    }
}
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Value { #[default] Null, Bool(bool), Num(f64), Str(String), Array(Vec<Value>), Object(Map) }
impl Value {
    pub fn get(&self, k: &str) -> Option<&Value> {
        if let Value::Object(m) = self { m.0.iter().find(|e| e.0 == k).map(|e| &e.1) } else { None }
    }
    pub fn as_str(&self) -> Option<&str> { if let Value::Str(s) = self { Some(s) } else { None } }
    pub fn as_array(&self) -> Option<&Vec<Value>> { if let Value::Array(a) = self { Some(a) } else { None } }
    pub fn as_bool(&self) -> Option<bool> { if let Value::Bool(b) = self { Some(*b) } else { None } }
    pub fn as_f64(&self) -> Option<f64> { if let Value::Num(n) = self { Some(*n) } else { None } }
    pub fn as_u64(&self) -> Option<u64> { match self { Value::Num(n) if *n >= 0.0 && n.fract() == 0.0 => Some(*n as u64), _ => None } }
    pub fn is_object(&self) -> bool { matches!(self, Value::Object(_)) }
    pub fn is_string(&self) -> bool { matches!(self, Value::Str(_)) }
}
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Value::Null => write!(f, "null"), Value::Bool(b) => write!(f, "{}", b), Value::Num(n) => write!(f, "{}", n),
            Value::Str(s) => write!(f, "{:?}", s),
            Value::Array(a) => { write!(f, "[")?; for (i, v) in a.iter().enumerate() { if i > 0 { write!(f, ",")?; } write!(f, "{}", v)?; } write!(f, "]") }
            Value::Object(m) => { write!(f, "{{")?; for (i, (k, v)) in m.0.iter().enumerate() { if i > 0 { write!(f, ",")?; } write!(f, "{:?}:{}", k, v)?; } write!(f, "}}") }
        }
    }
}
macro_rules! from_num { ($($t:ty),*) => { $(impl From<$t> for Value { fn from(n: $t) -> Value { Value::Num(n as f64) } })* } }
from_num!(i32, u32, u64, usize, f64);
impl From<bool> for Value { fn from(b: bool) -> Value { Value::Bool(b) } }
impl From<&str> for Value { fn from(s: &str) -> Value { Value::Str(s.to_string()) } }
impl From<String> for Value { fn from(s: String) -> Value { Value::Str(s) } }
impl From<&String> for Value { fn from(s: &String) -> Value { Value::Str(s.clone()) } }
#[macro_export]
macro_rules! json {
    (null) => { $crate::Value::Null };
    ([ $($t:tt)* ]) => {{ let mut v: Vec<$crate::Value> = Vec::new(); $crate::json_arr!(v; $($t)*); $crate::Value::Array(v) }};
    ({ $($t:tt)* }) => {{ let mut m = $crate::Map::new(); $crate::json_obj!(m; $($t)*); $crate::Value::Object(m) }};
    ($e:expr) => { $crate::to_value(&$e) };
}
#[macro_export]
macro_rules! json_arr {
    ($v:ident;) => {};
    ($v:ident; null $(, $($r:tt)*)?) => { $v.push($crate::Value::Null); $crate::json_arr!($v; $($($r)*)?); };
    ($v:ident; [ $($a:tt)* ] $(, $($r:tt)*)?) => { $v.push($crate::json!([ $($a)* ])); $crate::json_arr!($v; $($($r)*)?); };
    ($v:ident; { $($a:tt)* } $(, $($r:tt)*)?) => { $v.push($crate::json!({ $($a)* })); $crate::json_arr!($v; $($($r)*)?); };
    ($v:ident; $e:expr $(, $($r:tt)*)?) => { $v.push($crate::to_value(&$e)); $crate::json_arr!($v; $($($r)*)?); };
}
#[macro_export]
macro_rules! json_obj {
    ($m:ident;) => {};
    ($m:ident; $k:literal : null $(, $($r:tt)*)?) => { $m.insert($k, $crate::Value::Null); $crate::json_obj!($m; $($($r)*)?); };
    ($m:ident; $k:literal : [ $($a:tt)* ] $(, $($r:tt)*)?) => { $m.insert($k, $crate::json!([ $($a)* ])); $crate::json_obj!($m; $($($r)*)?); };
    ($m:ident; $k:literal : { $($a:tt)* } $(, $($r:tt)*)?) => { $m.insert($k, $crate::json!({ $($a)* })); $crate::json_obj!($m; $($($r)*)?); };
    ($m:ident; $k:literal : $e:expr $(, $($r:tt)*)?) => { $m.insert($k, $crate::to_value(&$e)); $crate::json_obj!($m; $($($r)*)?); };
}
impl From<Vec<Value>> for Value { fn from(v: Vec<Value>) -> Value { Value::Array(v) } }

pub trait ToVal { fn to_val(&self) -> Value; }
macro_rules! tv_num { ($($t:ty),*) => { $(impl ToVal for $t { fn to_val(&self) -> Value { Value::Num(*self as f64) } })* } }
tv_num!(i32, u32, u64, usize, f64);
impl ToVal for bool { fn to_val(&self) -> Value { Value::Bool(*self) } }
impl ToVal for str { fn to_val(&self) -> Value { Value::Str(self.to_string()) } }
impl ToVal for String { fn to_val(&self) -> Value { Value::Str(self.clone()) } }
impl ToVal for Value { fn to_val(&self) -> Value { self.clone() } }
impl ToVal for Vec<Value> { fn to_val(&self) -> Value { Value::Array(self.clone()) } }
impl<T: ToVal + ?Sized> ToVal for &T { fn to_val(&self) -> Value { (**self).to_val() } }
pub fn to_value<T: ToVal + ?Sized>(t: &T) -> Value { t.to_val() }
