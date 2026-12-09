//! What a model answered, checked against the JSON schema it was asked for: whatever the provider
//! promises, the answer is checked here before anyone reads it.
//!
//! The subset structured outputs take (OpenAI's strict mode, Anthropic's JSON outputs): `type`
//! (one or several, `integer` included), `enum`, `const`, `properties`, `required`,
//! `additionalProperties` (`false` or a schema), `items`, `anyOf`, and `$ref` to the schema's own
//! `$defs` or `definitions`. Other keywords (`minimum`, `pattern`, `format`…) are not checked.

use serde_json::Value;

/// Checks `value` against `schema`.
///
/// # Errors
///
/// The first place `value` does not match, and why: `$.groups[1].name: expected a string`.
pub fn validate(schema: &Value, value: &Value) -> Result<(), String> {
    check(schema, schema, value, "$", 0)
}

/// `$ref`s followed in a row, at most: a schema referring to itself without end is stopped.
const MAX_DEPTH: usize = 64;

fn check(root: &Value, schema: &Value, value: &Value, at: &str, depth: usize) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Err(format!("{at}: the schema nests too deep"));
    }
    let Some(schema) = schema.as_object() else {
        // `true` takes anything, `false` nothing.
        return match schema {
            Value::Bool(false) => Err(format!("{at}: nothing is allowed here")),
            _ => Ok(()),
        };
    };
    if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
        let target =
            resolve(root, reference).ok_or_else(|| format!("{at}: the schema's {reference:?} is not in it"))?;
        check(root, target, value, at, depth + 1)?;
    }
    if let Some(types) = schema.get("type") {
        let types: Vec<&str> = match types {
            Value::String(one) => vec![one.as_str()],
            Value::Array(many) => many.iter().filter_map(Value::as_str).collect(),
            _ => Vec::new(),
        };
        if !types.is_empty() && !types.iter().any(|kind| is(kind, value)) {
            return Err(format!("{at}: expected {}, got {}", expected(&types), describe(value)));
        }
    }
    if let Some(allowed) = schema.get("enum").and_then(Value::as_array)
        && !allowed.contains(value)
    {
        let allowed: Vec<String> = allowed.iter().map(Value::to_string).collect();
        return Err(format!("{at}: expected one of {}", allowed.join(", ")));
    }
    if let Some(only) = schema.get("const")
        && only != value
    {
        return Err(format!("{at}: expected {only}"));
    }
    if let Some(choices) = schema.get("anyOf").and_then(Value::as_array)
        && !choices
            .iter()
            .any(|choice| check(root, choice, value, at, depth + 1).is_ok())
    {
        return Err(format!("{at}: matches none of the choices"));
    }
    if let Value::Object(object) = value {
        let properties = schema.get("properties").and_then(Value::as_object);
        for name in schema.get("required").and_then(Value::as_array).into_iter().flatten() {
            if let Some(name) = name.as_str()
                && !object.contains_key(name)
            {
                return Err(format!("{at}: `{name}` is missing"));
            }
        }
        for (name, field) in object {
            let path = format!("{at}.{name}");
            match properties.and_then(|properties| properties.get(name)) {
                Some(property) => check(root, property, field, &path, depth + 1)?,
                None => match schema.get("additionalProperties") {
                    Some(Value::Bool(false)) => return Err(format!("{at}: `{name}` is not expected")),
                    Some(other @ Value::Object(_)) => check(root, other, field, &path, depth + 1)?,
                    _ => {}
                },
            }
        }
    }
    if let (Value::Array(items), Some(item)) = (value, schema.get("items")) {
        for (index, element) in items.iter().enumerate() {
            check(root, item, element, &format!("{at}[{index}]"), depth + 1)?;
        }
    }
    Ok(())
}

/// The schema `reference` names in `root`: `#/$defs/x`, `#/definitions/x`, `#`.
fn resolve<'a>(root: &'a Value, reference: &str) -> Option<&'a Value> {
    let pointer = reference.strip_prefix('#')?;
    root.pointer(pointer)
}

fn is(kind: &str, value: &Value) -> bool {
    match kind {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        "number" => value.is_number(),
        "integer" => value.is_i64() || value.is_u64() || value.as_f64().is_some_and(|number| number.fract() == 0.0),
        _ => true,
    }
}

fn expected(types: &[&str]) -> String {
    let named: Vec<String> = types
        .iter()
        .map(|kind| match *kind {
            "object" => "an object".to_owned(),
            "array" => "an array".to_owned(),
            "integer" => "an integer".to_owned(),
            "null" => "null".to_owned(),
            other => format!("a {other}"),
        })
        .collect();
    named.join(" or ")
}

fn describe(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "an array",
        Value::Object(_) => "an object",
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn brief() -> Value {
        json!({
            "type": "object",
            "properties": {
                "headline": {"type": "string"},
                "care": {"enum": ["low", "high"]},
                "groups": {"type": "array", "items": {"$ref": "#/$defs/group"}},
                "score": {"type": ["integer", "null"]}
            },
            "required": ["headline", "care"],
            "additionalProperties": false,
            "$defs": {
                "group": {
                    "type": "object",
                    "properties": {"name": {"type": "string"}},
                    "required": ["name"],
                    "additionalProperties": false
                }
            }
        })
    }

    #[test]
    fn an_answer_matching_the_schema_passes() {
        let answer = json!({"headline": "CI fails", "care": "high", "groups": [{"name": "a"}], "score": 3});
        assert_eq!(validate(&brief(), &answer), Ok(()));
        assert_eq!(
            validate(&brief(), &json!({"headline": "", "care": "low", "score": null})),
            Ok(())
        );
        assert_eq!(
            validate(&brief(), &json!({"headline": "", "care": "low", "score": 2.0})),
            Ok(())
        );
    }

    #[test]
    fn the_first_mismatch_says_where_and_why() {
        let schema = brief();
        for (answer, why) in [
            (json!([]), "$: expected an object, got an array"),
            (json!({"care": "low"}), "$: `headline` is missing"),
            (
                json!({"headline": 1, "care": "low"}),
                "$.headline: expected a string, got a number",
            ),
            (
                json!({"headline": "", "care": "meh"}),
                "$.care: expected one of \"low\", \"high\"",
            ),
            (
                json!({"headline": "", "care": "low", "extra": 1}),
                "$: `extra` is not expected",
            ),
            (
                json!({"headline": "", "care": "low", "groups": [{"name": "a"}, {}]}),
                "$.groups[1]: `name` is missing",
            ),
            (
                json!({"headline": "", "care": "low", "score": 1.5}),
                "$.score: expected an integer or null, got a number",
            ),
        ] {
            assert_eq!(validate(&schema, &answer), Err(why.to_owned()));
        }
    }

    #[test]
    fn any_of_const_and_a_missing_ref() {
        let schema = json!({"anyOf": [{"const": "none"}, {"type": "object"}]});
        assert_eq!(validate(&schema, &json!("none")), Ok(()));
        assert_eq!(validate(&schema, &json!({})), Ok(()));
        assert_eq!(
            validate(&schema, &json!("some")),
            Err("$: matches none of the choices".to_owned())
        );
        let broken = json!({"$ref": "#/$defs/nowhere"});
        assert!(validate(&broken, &json!(1)).is_err());
        let endless = json!({"$defs": {"a": {"$ref": "#/$defs/a"}}, "$ref": "#/$defs/a"});
        assert!(validate(&endless, &json!(1)).is_err(), "stopped, not overflowing");
    }
}
