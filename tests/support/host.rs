use mslang::{
    Context, FunctionParameter, FunctionSignature, HostObject, Result, Value,
    constants::{lexer_type::*, variable_type::*},
    lexer::TokenSet,
    parse, parse_expression, parse_fragment, parse_program, parse_timezone,
};
use serde_json::json;
use std::cell::Cell;

pub fn eof() {
    assert!(
        parse_fragment("return true;", &TokenSet::default())
            .unwrap_err()
            .message
            .contains("ltEof")
    )
}
pub fn token_set() {
    let a = TokenSet::one(ltSemicolon);
    let b = a.with(&[ltComma, ltRPar]);
    assert!(a.contains(ltSemicolon));
    assert!(!a.contains(ltComma));
    assert!(b.contains(ltRPar));
    assert_eq!(a.0.len(), 1);
    assert_eq!(b.names().unwrap(), ["ltSemicolon", "ltComma", "ltRPar"]);
    assert!(TokenSet(vec![9999]).names().is_err())
}
pub fn variable_types() {
    let mut ids = mslang::constants::variable_type::VALUES
        .iter()
        .map(|p| p.1)
        .collect::<Vec<_>>();
    ids.sort();
    ids.dedup();
    for pair in ids.windows(2) {
        assert_eq!(pair[0] + 1, pair[1])
    }
}
pub fn bool_cast() {
    assert_eq!(Value::Bool(true).as_number(), Some(1.));
    assert_eq!(Value::Bool(false).as_number(), Some(0.))
}
pub fn undefined_cast() {
    assert_eq!(Value::Undefined.as_string().as_deref(), Some("undefined"))
}
pub fn required_count() {
    let sig = FunctionSignature(
        [("a", true), ("b", false), ("c", true)]
            .map(|(name, required)| FunctionParameter {
                variable_type: Some(vtNumber),
                required,
                ..FunctionParameter::new(name)
            })
            .into(),
    );
    assert_eq!(sig.required_count(), 2)
}
pub fn parameter_type() {
    let mut p = FunctionParameter::new("x");
    assert!(p.variable_type.is_none());
    p.default = Some(Value::Number(5.));
    assert_eq!(
        p.default_value().unwrap_err().message,
        "Parameter \"x\" has a default value but no type"
    )
}
pub fn invalid_number() {
    let mut n = Value::Number(5.);
    assert_eq!(
        n.set_value(Value::String("x".into())).unwrap_err().code,
        "RuntimeError"
    );
    assert_eq!(n, Value::Number(5.));
}
pub fn reference_parameter() {
    let x = FunctionParameter {
        passed_by_reference: true,
        ..FunctionParameter::new("x")
    };
    assert!(x.passed_by_reference);
    assert!(!FunctionParameter::new("y").passed_by_reference);
}
pub fn null_in_array() {
    let v = Value::from_json(&json!([1, null, 3]));
    let Value::Array(a) = v else { panic!() };
    assert_eq!(a[1].type_id(), vtNull);
    assert_eq!(a[1].as_string().as_deref(), Some("null"))
}
pub fn extra_args() {
    let p = parse_program("function f(a) { return a; } return f(1,2,3);").unwrap();
    let mut c = p.create_context();
    assert_eq!(c.exec().unwrap(), Value::Number(1.));
    assert_eq!(c.warnings().len(), 1);
    assert!(c.warnings()[0].contains("expected at most 1"))
}
pub fn timezone() {
    for (s, v) in [("+03:00", 180), ("-05:30", -330), ("UTC", 0), ("180", 180)] {
        assert_eq!(parse_timezone(s).unwrap(), v)
    }
    assert!(parse_timezone("Europe/Moscow").is_err());
}
pub fn date_components() {
    let p = parse_program(
        "let d=DateTime.fromTimestamp(1717243800);return [d.Hour,d.Time,d.toString()];",
    )
    .unwrap();
    for (offset, hour, time, text, iso) in [
        (
            0.,
            12,
            43800,
            "2024-06-01 12:10:00",
            "2024-06-01T12:10:00+00:00",
        ),
        (
            180.,
            15,
            54600,
            "2024-06-01 15:10:00",
            "2024-06-01T15:10:00+03:00",
        ),
        (
            -330.,
            6,
            24000,
            "2024-06-01 06:40:00",
            "2024-06-01T06:40:00-05:30",
        ),
    ] {
        let mut c = p.create_context();
        c.set_config("timezone", Value::Number(offset));
        assert_eq!(c.exec().unwrap().to_json(), json!([hour, time, text]));
        assert_eq!(
            c.date_to_primitive(1717243800).unwrap(),
            Value::String(iso.into())
        );
    }
}
pub fn registered() {
    let p = parse("return [k,z,Math];").unwrap();
    let mut c = p.create_context();
    let num = Value::Number;
    c.register_value("k", num(1.), false).unwrap();
    for (k, v) in [("k", 2.), ("Math", 0.)] {
        let e = c.register_value(k, num(v), false).unwrap_err();
        assert_eq!(e.code, "DuplicateName");
        assert_eq!(e.message, format!("Name \"{k}\" is already registered"));
    }
    c.register_value("z", num(3.), false).unwrap();
    c.register_value("k", num(2.), true).unwrap();
    c.register_value("Math", num(9.), true).unwrap();
    assert_eq!(c.exec().unwrap().to_json(), json!([2, 3, 9]));
}
pub fn host_change() {
    struct Fields(Cell<f64>);
    impl HostObject for Fields {
        fn get(&self, k: &str) -> Result<Value> {
            Ok(if k == "Number1" {
                Value::Number(self.0.get())
            } else {
                Value::Null
            })
        }
        fn set(&self, k: &str, value: Value) -> Result<()> {
            assert_eq!(k, "Number1");
            self.0.set(value.as_number().unwrap());
            Ok(())
        }
    }
    let fields = Fields(Cell::new(10.));
    for (code, expected) in [
        ("Fields.Number1++;", Value::Void),
        ("return Fields.Number1;", Value::Number(11.)),
    ] {
        let p = parse_program(code).unwrap();
        let mut c = p.create_context();
        c.set_host_object("Fields", &fields);
        assert_eq!(c.exec().unwrap(), expected);
    }
}
pub fn isolated() {
    let p = parse_expression("a * 2").unwrap();
    for (a, b) in [(1., 2.), (2., 4.), (3., 6.)] {
        let mut c = p.create_context();
        c.set_variable("a", Value::Number(a));
        assert_eq!(c.exec().unwrap(), Value::Number(b));
    }
}
fn allocation(src: &str) -> u64 {
    let p = parse_program(src).unwrap();
    let mut c = p.create_context();
    c.exec().unwrap();
    c.allocated_bytes()
}
pub fn allocated_string() {
    assert!(allocation("let s = \"abc\" + \"def\"; return s;") >= 6);
}
pub fn allocated_arrays() {
    assert!(allocation("let a=[10,20,30]; let k=a.keys(); let v=a.values(); return 1;") >= 96);
}
pub fn allocated_methods() {
    let base = allocation("let a=[1,2,3];return 1;");
    for (method, bytes) in [
        ("keys()", 48),
        ("values()", 48),
        ("reverse()", 48),
        ("flip()", 48),
        ("concat(4,5)", 80),
    ] {
        assert_eq!(
            allocation(&format!("let a=[1,2,3];a.{method};return 1;")) - base,
            bytes
        );
    }
}
pub fn host_array_budget() {
    let p = parse_program("return a[2];").unwrap();
    let mut c = p.create_context();
    c.set_variable("a", Value::from_json(&json!(["abcd", "xy", 5, true, null])));
    assert_eq!(c.exec().unwrap(), Value::Number(5.));
    assert_eq!(c.allocated_bytes(), 86);
}
pub fn invocation() {
    let p = parse("return 1;").unwrap();
    let ctx = p.create_context();
    let abs = ctx.builtin_method("Math", "abs").unwrap();
    assert_eq!(
        abs.invoke_arguments(&ctx, &[&5i32]).unwrap_err().message,
        "Argument must be instance of StackVariable"
    );
    assert_eq!(
        abs.invoke(&ctx, &[Value::Number(-5.)]).unwrap(),
        Value::Number(5.)
    )
}
pub fn entry_names() {
    assert_eq!(
        Value::String("abc".into()).method_name("indexOf"),
        Some("IndexOf")
    );
    assert_eq!(Value::Array(vec![]).method_name("indexOf"), Some("IndexOf"));
}
pub fn string_type() {
    assert_eq!(Value::String("x".into()).type_name(), "string");
}
pub fn timed() {
    let p = parse_program("let i = 0; while (true) { i = i + 1; }").unwrap();
    let mut c: Context = p.create_context();
    c.limit_time_ms = 50;
    let start = std::time::Instant::now();
    assert_eq!(c.exec().unwrap_err().code, "TimeLimit");
    assert!(start.elapsed().as_secs() < 5);
}
