//! Compares two states as JSON: which fields changed, which of them are secret, and how to put them back.
//! Undo and the history are built on this. It does not read or write files.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

/// One field that changed. A list counts as one field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Field {
    pub path: Vec<String>,
    /// `None`: the field did not exist.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub before: Option<Value>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub after: Option<Value>,
    /// It touches a secret, so its values are not kept.
    #[serde(default)]
    pub secret: bool,
}

/// A `null` that is there is not the same as nothing.
fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(d).map(Some)
}

pub fn diff(before: &Value, after: &Value) -> Vec<Field> {
    fn walk(a: Option<&Value>, b: Option<&Value>, path: &mut Vec<String>, out: &mut Vec<Field>) {
        if a == b {
            return;
        }
        if let (Some(Value::Object(x)), Some(Value::Object(y))) = (a, b) {
            let mut keys: Vec<&String> = x.keys().chain(y.keys()).collect();
            keys.sort();
            keys.dedup();
            for k in keys {
                path.push(k.clone());
                walk(x.get(k), y.get(k), path, out);
                path.pop();
            }
            return;
        }
        out.push(Field {
            path: path.clone(),
            before: a.cloned(),
            after: b.cloned(),
            secret: false,
        });
    }
    let mut out = Vec::new();
    walk(Some(before), Some(after), &mut Vec::new(), &mut out);
    out
}

/// Drops the values of every field that is a secret, is inside one or contains one, and the names
/// of whatever is inside one. In a secret path, `*` stands for any key. `values` are secrets sent in
/// this call: a field that holds one is a secret too, even if nobody said so.
pub fn hide(fields: Vec<Field>, secrets: &[String], values: &[&Value]) -> Vec<Field> {
    let mut out: Vec<Field> = Vec::new();
    for mut f in fields {
        let named = secrets.iter().filter_map(|s| reach(&f.path, Some(s))).min();
        let key = f
            .path
            .iter()
            .position(|k| holds(&k.as_str().into(), values));
        let inside = [&f.before, &f.after]
            .into_iter()
            .flatten()
            .any(|v| holds(v, values));
        if let Some(keep) = named
            .into_iter()
            .chain(key)
            .min()
            .or(inside.then_some(f.path.len()))
        {
            f.path.truncate(keep);
            f = Field {
                path: f.path,
                before: None,
                after: None,
                secret: true,
            };
            if out.contains(&f) {
                continue;
            }
        }
        out.push(f);
    }
    out
}

/// How many keys of `path` it takes to get to the secret, or all of them if the secret is further in.
/// A key can have dots of its own, so every way of reading the secret counts.
fn reach(path: &[String], secret: Option<&str>) -> Option<usize> {
    let (Some((key, path)), Some(secret)) = (path.split_first(), secret) else {
        return Some(0);
    };
    let after = |start: &str| match secret.strip_prefix(start)? {
        "" => Some(None),
        rest => rest.strip_prefix('.').map(Some),
    };
    [after("*"), after(key)]
        .into_iter()
        .flatten()
        .filter_map(|rest| reach(path, rest))
        .min()
        .map(|n| n + 1)
}

/// Takes a field out. `*` stands for any key or any item of a list, and a key can have dots of its
/// own. A whole item is left empty and not taken out, so that how many there are still counts.
pub fn without(v: &mut Value, field: &str) {
    if let Value::Array(l) = v {
        let (first, rest) = field
            .split_once('.')
            .map_or((field, None), |(a, b)| (a, Some(b)));
        for (i, v) in l.iter_mut().enumerate() {
            if first == "*" || first == i.to_string() {
                match rest {
                    Some(rest) => without(v, rest),
                    None => *v = Value::Null,
                }
            }
        }
        return;
    }
    let Some(m) = v.as_object_mut() else { return };
    m.retain(|k, v| {
        for start in ["*", k.as_str()] {
            match field.strip_prefix(start) {
                Some("") => return false,
                Some(rest) => {
                    if let Some(rest) = rest.strip_prefix('.') {
                        without(v, rest);
                    }
                }
                None => {}
            }
        }
        true
    });
}

/// Whether one of these secrets is somewhere in `v`. Short ones have to be the whole text, or they
/// would be found everywhere.
fn holds(v: &Value, secrets: &[&Value]) -> bool {
    let text = |t: &str| {
        secrets.iter().any(|s| match s {
            Value::String(s) => match s.trim() {
                "" => false,
                s if s.len() < 4 => t == s,
                s => t.contains(s),
            },
            Value::Number(n) => t == n.to_string(),
            Value::Array(l) => holds(&t.into(), &l.iter().collect::<Vec<_>>()),
            _ => false,
        })
    };
    match v {
        Value::String(t) => text(t),
        // `5` and `5.0` are the same number.
        Value::Number(n) => {
            let same = |s: &&Value| s.as_f64().is_some_and(|s| Some(s) == n.as_f64());
            text(&n.to_string()) || secrets.iter().any(same)
        }
        Value::Array(l) => l.iter().any(|v| holds(v, secrets)),
        Value::Object(m) => m.iter().any(|(k, v)| text(k) || holds(v, secrets)),
        _ => false,
    }
}

/// Whether a change to one can have touched the other: they are the same, or one is inside the other.
pub fn related(a: &[String], b: &[String]) -> bool {
    a.iter().zip(b).all(|(x, y)| x == y)
}

fn at<'a>(v: &'a Value, path: &[String]) -> Option<&'a Value> {
    path.iter().try_fold(v, |v, k| v.get(k))
}
/// Every field is as it was before the change: it was never saved, or somebody already put it back.
pub fn is_before(v: &Value, fields: &[Field]) -> bool {
    fields.iter().all(|f| at(v, &f.path) == f.before.as_ref())
}

/// Puts those fields back. If one changed later nothing is touched, and its name is returned.
pub fn revert(v: &Value, fields: &[Field]) -> Result<Value, String> {
    let mut v = v.clone();
    for f in fields {
        let clash = || f.path.join(".");
        if at(&v, &f.path) != f.after.as_ref() {
            return Err(clash());
        }
        let Some((last, parents)) = f.path.split_last() else {
            // The whole state is one field.
            v = f.before.clone().ok_or_else(clash)?;
            continue;
        };
        let parent = parents
            .iter()
            .try_fold(&mut v, |v, k| v.get_mut(k))
            .and_then(Value::as_object_mut)
            .ok_or_else(clash)?;
        match &f.before {
            Some(x) => parent.insert(last.clone(), x.clone()),
            None => parent.remove(last),
        };
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn takes_fields_out() {
        let all = json!({"p": 1, "a.b": {"p": 1, "q": 2}, "l": [{"p": 1, "q": 2}, {"p": 3}], "n": [1, 2]});
        for (field, at, left) in [
            ("p", "/p", None),
            ("a.b.p", "/a.b", Some(json!({"q": 2}))),
            ("*.p", "/a.b", Some(json!({"q": 2}))),
            ("l.*.p", "/l", Some(json!([{"q": 2}, {}]))),
            ("l.1.p", "/l", Some(json!([{"p": 1, "q": 2}, {}]))),
            ("n.*", "/n", Some(json!([null, null]))),
            ("n.x", "/n", Some(json!([1, 2]))),
        ] {
            let mut v = all.clone();
            without(&mut v, field);
            assert_eq!(v.pointer(at), left.as_ref(), "{field}");
        }
    }

    #[test]
    fn goes_back_field_by_field() {
        let (a, b) = (
            json!({"x": 1, "y": {"z": null}, "l": [1]}),
            json!({"x": 2, "y": {"w": 3}, "l": [1, 2]}),
        );
        let d = diff(&a, &b);
        // They go through a file on the way.
        let d: Vec<Field> = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
        assert_eq!(revert(&b, &d).unwrap(), a);
        assert!(is_before(&a, &d) && !is_before(&b, &d));
        let mut later = b.clone();
        later["other"] = json!(true);
        assert_eq!(
            revert(&later, &d).unwrap()["other"],
            true,
            "a later change elsewhere stays"
        );
        later["x"] = json!(9);
        assert_eq!(revert(&later, &d), Err("x".into()));
    }

    #[test]
    fn a_secret_hides_what_is_above_and_below_it() {
        let secrets = ["users.*.token".to_owned()];
        let one = |path: &[&str]| {
            let f = Field {
                path: path.iter().map(|x| x.to_string()).collect(),
                before: Some(json!("old")),
                after: Some(json!("new")),
                secret: false,
            };
            hide(vec![f], &secrets, &[]).remove(0)
        };
        for p in [
            &["users"][..],
            &["users", "ann"],
            &["users", "ann", "token"],
            &["users", "ann", "token", "part"],
        ] {
            let f = one(p);
            assert!(
                f.secret && f.before.is_none() && f.after.is_none() && f.path.len() <= 3,
                "{p:?}"
            );
        }
        assert!(!one(&["users", "ann", "name"]).secret && !one(&["other"]).secret);
    }

    #[test]
    fn a_secret_is_found_by_its_name_or_by_its_value() {
        let field = |path: &[&str], after: Value| Field {
            path: path.iter().map(|x| x.to_string()).collect(),
            before: None,
            after: Some(after),
            secret: false,
        };
        let secret = |f: Field, names: &[&str], values: &[&Value]| {
            let names: Vec<String> = names.iter().map(|s| s.to_string()).collect();
            hide(vec![f], &names, values).remove(0).secret
        };
        let dotted = || field(&["keys", "example.com", "x"], json!(1));
        assert!(secret(dotted(), &["keys.example.com"], &[]));
        assert!(secret(dotted(), &["keys.*.x"], &[]));
        assert!(!secret(dotted(), &["keys.example.org"], &[]));
        assert!(!secret(dotted(), &["keys.example"], &[]));
        let (long, short, pin) = (json!("abcdef"), json!("ab"), json!(1234));
        for v in [json!("xxabcdefxx"), json!(["abcdef"]), json!({"abcdef": 1})] {
            assert!(secret(field(&["f"], v), &[], &[&long]));
        }
        assert!(secret(field(&["f"], json!([1234])), &[], &[&pin]));
        assert!(!secret(field(&["f"], json!("cab")), &[], &[&short]));
        let f = hide(vec![field(&["keys", "abcdef"], json!(1))], &[], &[&long]).remove(0);
        assert_eq!((f.secret, f.path), (true, vec!["keys".to_owned()]));
    }
}
