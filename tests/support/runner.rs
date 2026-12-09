use mslang::{MslangError, Value, parse, parse_expression, parse_program};
use serde_json::{Value as Json, json};
use std::sync::LazyLock;
static GROUPS: LazyLock<Json> =
    LazyLock::new(|| serde_json::from_str(include_str!("../reference.json")).unwrap());
static PHP_VARIANTS: LazyLock<Json> =
    LazyLock::new(|| serde_json::from_str(include_str!("../php-variants.json")).unwrap());

pub fn normalize(v: Value) -> Json {
    match v {
        Value::Array(a) => Json::Array(a.into_iter().map(normalize).collect()),
        Value::Map(x) => Json::Array(x.into_values().map(normalize).collect()),
        Value::Date(_) | Value::Object(_) => json!("<object>"),
        Value::Number(x) if !x.is_finite() => json!(if x.is_nan() {
            "NaN"
        } else if x > 0. {
            "Infinity"
        } else {
            "-Infinity"
        }),
        other => other.to_json(),
    }
}

fn evaluate(c: &Json) -> Result<Json, MslangError> {
    let src = c["src"].as_str().unwrap();
    let script = match c["mode"].as_str() {
        Some("auto") => parse(src),
        Some("expression") => parse_expression(src),
        _ => parse_program(src),
    }?;
    if c["parseOnly"] == true {
        assert_eq!(
            c["kind"],
            if script.is_expression() {
                "expression"
            } else {
                "program"
            },
            "{src}"
        );
        if let Some(ast) = c.get("ast") {
            assert_eq!(script.to_ast(), ast, "{src}");
        }
        assert_eq!(c["warnings"], json!(script.warnings()), "{src}");
        return Ok(Json::Null);
    }
    let mut ctx = script.create_context();
    ctx.now = Some(1717243800);
    ctx.random_seed = Some(1);
    ctx.limit_steps = c["steps"].as_u64().unwrap_or(0);
    ctx.limit_time_ms = c["ms"].as_u64().unwrap_or(0);
    ctx.limit_alloc_bytes = c["bytes"].as_u64().unwrap_or(0);
    for (k, v) in c["vars"].as_object().into_iter().flatten() {
        ctx.set_variable(k, Value::from_json(v));
    }
    for (k, v) in c["config"].as_object().into_iter().flatten() {
        ctx.set_config(k, Value::from_json(v));
    }
    for name in c["functions"].as_array().into_iter().flatten() {
        assert_eq!(name, "count");
        ctx.register_function("count", |args| Ok(Value::Number(args.len() as f64)))?;
    }
    let v = ctx.exec()?;
    if let Some(t) = c.get("valueType") {
        assert_eq!(json!(v.type_id()), *t, "{src}");
    }
    for (name, expected) in c["outputs"].as_object().into_iter().flatten() {
        assert_eq!(
            ctx.get_variable(name)?.map(normalize).unwrap_or(Json::Null),
            *expected,
            "{src}"
        );
    }
    Ok(normalize(v))
}
pub fn check(c: &Json, expected: &Json) {
    let result = evaluate(c);
    if c["parseOnly"] == true && c.get("error").is_none() {
        result.unwrap();
        return;
    }
    let actual = match result {
        Ok(v) => v,
        Err(e) => {
            if let Some(pattern) = c["pattern"].as_str() {
                assert!(
                    regex::Regex::new(pattern).unwrap().is_match(&e.to_string()),
                    "Expected /{pattern}/, got {e} for {}",
                    c["src"]
                );
            }
            let details = json!({"code":e.code,"message":e.message,"line":e.line,"column":e.column,"endLine":e.end_line,"endColumn":e.end_column});
            for field in ["line", "column", "message", "endLine", "endColumn"] {
                if let Some(expected) = c.get(field) {
                    assert_eq!(details[field], *expected, "{c}");
                }
            }
            if let Some(expected) = c.get("details") {
                assert_eq!(details, *expected);
            }
            json!({"error":e.code})
        }
    };
    assert_eq!(
        Value::from_json(&actual),
        Value::from_json(expected),
        "{}",
        c["src"]
    );
}
pub fn group(name: &str, extra: bool) {
    let group = GROUPS
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["name"] == name)
        .unwrap();
    let checks = group["checks"].as_array().unwrap();
    assert!(extra || !checks.is_empty(), "Missing Rust tests for {name}");
    for c in checks
        .iter()
        .chain(PHP_VARIANTS[name].as_array().into_iter().flatten())
    {
        let expected = if c.get("error").is_some() {
            json!({"error":c["error"]})
        } else {
            c["value"].clone()
        };
        check(c, &expected);
    }
}
