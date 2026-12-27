//! JSON as JavaScript reads and writes it, and checks of its shape (what Zod did in the TypeScript CLI).

use crate::js::{self, re};
use serde_json::{Map, Value, json};

pub type Object = Map<String, Value>;

/// `JSON.parse`. JavaScript reads half of a surrogate pair; here it becomes U+FFFD, a character no
/// rule names either. In a key it is refused: two keys could become one, and hide what the first holds.
pub fn parse_json(text: &str) -> Option<Value> {
    let half = re!(
        r"(\\\\)|\\u[dD][89abAB][0-9a-fA-F]{2}\\u[dD][c-fC-F][0-9a-fA-F]{2}|(\\u[dD][89a-fA-F][0-9a-fA-F]{2})"
    );
    let fixed = half.replace_all(text, |m| {
        if m.get(2).is_some() {
            r"\ufffd"
        } else {
            m.text(0)
        }
        .into()
    });
    let read = serde_json::from_str(&fixed).ok()?;
    (fixed == text || !has_lost_key(&read)).then_some(read)
}

fn has_lost_key(v: &Value) -> bool {
    match v {
        Value::Array(all) => all.iter().any(has_lost_key),
        Value::Object(o) => o
            .iter()
            .any(|(k, v)| k.contains('\u{fffd}') || has_lost_key(v)),
        _ => false,
    }
}

/// `Object.entries`: keys that are whole numbers first, in order.
pub fn entries(o: &Object) -> Vec<(&String, &Value)> {
    let index = |key: &str| {
        key.parse::<u32>()
            .ok()
            .filter(|n| *n < u32::MAX && n.to_string() == key)
    };
    let mut all: Vec<_> = o.iter().collect();
    all.sort_by_key(|(key, _)| index(key).map_or((1, 0), |n| (0, n)));
    all
}

/// `JSON.stringify`.
pub fn stringify(v: &Value) -> String {
    match v {
        Value::Number(n) => js::number(n.as_f64().unwrap_or(f64::NAN)),
        Value::Array(all) => {
            format!(
                "[{}]",
                all.iter().map(stringify).collect::<Vec<_>>().join(",")
            )
        }
        Value::Object(o) => {
            let member = |(k, v): (&String, &Value)| format!("{}:{}", json!(k), stringify(v));
            format!(
                "{{{}}}",
                entries(o)
                    .into_iter()
                    .map(member)
                    .collect::<Vec<_>>()
                    .join(",")
            )
        }
        _ => v.to_string(),
    }
}

/// A file of settings: two spaces a level, a new line at the end. Keys and numbers stay as they were
/// written, since the file is somebody's own.
pub fn pretty(v: &Value) -> String {
    format!("{v:#}\n")
}

/// `String(v)`. None where it throws: an object whose own `toString` is data.
pub fn as_text(v: &Value) -> Option<String> {
    Some(match v {
        Value::String(s) => s.clone(),
        Value::Array(all) => {
            let item = |v: &Value| {
                if v.is_null() {
                    Some(String::new())
                } else {
                    as_text(v)
                }
            };
            all.iter().map(item).collect::<Option<Vec<_>>>()?.join(",")
        }
        Value::Object(o) if o.contains_key("toString") => return None,
        Value::Object(_) => "[object Object]".into(),
        _ => stringify(v),
    })
}

/// `String(o[key] ?? '')`.
pub fn text_of(o: &Value, key: &str) -> String {
    o.get(key)
        .filter(|v| !v.is_null())
        .and_then(as_text)
        .unwrap_or_default()
}

/// `o[key]` when it is text, else `""`.
pub fn str_of<'v>(o: &'v Value, key: &str) -> &'v str {
    o.get(key).and_then(Value::as_str).unwrap_or_default()
}

pub fn array_of<'v>(o: &'v Value, key: &str) -> &'v [Value] {
    o.get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

pub fn count_of(o: &Value, key: &str) -> u64 {
    o.get(key).and_then(whole).unwrap_or_default()
}

/// A whole number, however it is written (`20.0`).
pub fn whole(v: &Value) -> Option<u64> {
    let n = v.as_f64()?;
    (n.fract() == 0.0 && (0.0..=9_007_199_254_740_991.0).contains(&n)).then_some(n as u64)
}

/// What a value must look like.
pub enum Shape {
    Any,
    Bool,
    /// Only `true`.
    True,
    Text,
    /// Text that passes, and what it is when it doesn't.
    Like(fn(&str) -> bool, &'static str),
    OneOf(&'static [&'static str]),
    Whole(u64, u64),
    /// The items' shape, and the fewest and most of them.
    List(Box<Shape>, usize, usize),
    /// Lists of exactly these.
    Tuple(Vec<Shape>),
    Null(Box<Shape>),
    /// Each field with whether it must be there. Others are dropped.
    Fields(Vec<(&'static str, bool, Shape)>),
    /// The same, but another field is an error.
    Only(Vec<(&'static str, bool, Shape)>),
}

impl Shape {
    pub fn list(of: Self) -> Self {
        Self::List(Box::new(of), 0, usize::MAX)
    }

    pub fn or_null(self) -> Self {
        Self::Null(Box::new(self))
    }

    /// `v` with only what the shape knows, or where it is wrong and how.
    pub fn read(&self, v: &Value) -> Result<Value, String> {
        self.at("", v)
    }

    fn at(&self, path: &str, v: &Value) -> Result<Value, String> {
        let wrong = |what: &str| {
            let place = if path.is_empty() { "it" } else { path };
            Err(format!("{place}: expected {what}"))
        };
        let below = |key: &str| {
            if path.is_empty() {
                key.into()
            } else {
                format!("{path}.{key}")
            }
        };
        let is = |ok: bool, what: &str| if ok { Ok(v.clone()) } else { wrong(what) };
        match self {
            Self::Any => Ok(v.clone()),
            Self::Bool => is(v.is_boolean(), "true or false"),
            Self::True => is(v == &Value::Bool(true), "true"),
            Self::Text => is(v.is_string(), "text"),
            Self::Like(passes, what) => is(v.as_str().is_some_and(passes), what),
            Self::OneOf(all) => is(
                v.as_str().is_some_and(|s| all.contains(&s)),
                &format!("one of {}", all.join(", ")),
            ),
            Self::Whole(least, most) => is(
                whole(v).is_some_and(|n| (*least..=*most).contains(&n)),
                "a whole number in its range",
            ),
            Self::Null(shape) => {
                if v.is_null() {
                    Ok(Value::Null)
                } else {
                    shape.at(path, v)
                }
            }
            Self::List(shape, least, most) => {
                let Some(all) = v.as_array() else {
                    return wrong("a list");
                };
                if !(*least..=*most).contains(&all.len()) {
                    return wrong(&format!("a list of {least} to {most}"));
                }
                all.iter()
                    .enumerate()
                    .map(|(i, v)| shape.at(&below(&i.to_string()), v))
                    .collect()
            }
            Self::Tuple(shapes) => {
                let Some(all) = v.as_array().filter(|all| all.len() == shapes.len()) else {
                    return wrong(&format!("a list of {}", shapes.len()));
                };
                shapes
                    .iter()
                    .zip(all)
                    .enumerate()
                    .map(|(i, (shape, v))| shape.at(&below(&i.to_string()), v))
                    .collect()
            }
            Self::Fields(fields) | Self::Only(fields) => {
                let Some(o) = v.as_object() else {
                    return wrong("an object");
                };
                let mut out = Object::new();
                for (key, required, shape) in fields {
                    match o.get(*key) {
                        Some(v) => {
                            out.insert((*key).into(), shape.at(&below(key), v)?);
                        }
                        None if *required => return Err(format!("{}: missing", below(key))),
                        None => {}
                    }
                }
                if let (Self::Only(_), Some(key)) =
                    (self, o.keys().find(|k| !out.contains_key(k.as_str())))
                {
                    return Err(format!("{}: unknown key", below(key)));
                }
                Ok(Value::Object(out))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shape_keeps_what_it_knows_and_says_what_is_wrong() {
        let shape = Shape::Fields(vec![
            ("a", true, Shape::Whole(1, 5)),
            (
                "b",
                false,
                Shape::Only(vec![("c", false, Shape::OneOf(&["x", "y"]))]),
            ),
        ]);
        let read = |v: Value| shape.read(&v);
        assert_eq!(read(json!({"z": 1, "a": 2.0})), Ok(json!({"a": 2.0})));
        assert_eq!(read(json!({})), Err("a: missing".into()));
        assert_eq!(
            read(json!({"a": 6})),
            Err("a: expected a whole number in its range".into())
        );
        assert_eq!(
            read(json!({"a": 1, "b": {"d": 1}})),
            Err("b.d: unknown key".into())
        );
        assert_eq!(
            read(json!({"a": 1, "b": {"c": "z"}})),
            Err("b.c: expected one of x, y".into())
        );
    }
}
