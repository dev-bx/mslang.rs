//! Имена методов, доступных скрипту и приложению-хосту.
use crate::constants::error_code;
use crate::{Context, MslangError, Result, Value};
use std::any::Any;

pub(crate) fn methods(class: &str) -> &'static [&'static str] {
    match class {
        "Value" => &["ToString"],
        "StringValue" => &[
            "Contains",
            "StartsWith",
            "EndsWith",
            "ToUpper",
            "ToLower",
            "Length",
            "Trim",
            "SubString",
            "Concat",
            "IndexOf",
            "CharCodeAt",
            "CharAt",
            "Split",
            "Replace",
            "ReplaceAll",
            "Repeat",
            "Slice",
            "PadStart",
            "PadEnd",
            "TrimStart",
            "TrimEnd",
        ],
        "ArrayValue" => &[
            "Count",
            "Contains",
            "IndexOf",
            "push",
            "pop",
            "join",
            "concat",
            "keys",
            "values",
            "flip",
            "reverse",
            "shift",
            "unshift",
            "fill",
            "includes",
            "unique",
            "slice",
            "splice",
            "sort",
            "flat",
            "map",
            "filter",
            "reduce",
            "find",
            "findIndex",
            "some",
            "every",
            "forEach",
        ],
        "NumberValue" => &["ToFixed"],
        "DateTime" => &[
            "AddDays",
            "AddHours",
            "AddMinutes",
            "AddSeconds",
            "FromTimestamp",
            "Format",
            "Parse",
        ],
        "Array" => &["isArray", "from"],
        "String" => &["fromCharCode"],
        "JSON" => &["parse", "stringify"],
        "Base64" => &["encode", "decode"],
        "Hash" => &["md5", "sha1", "crc32"],
        "Math" => &[
            "abs", "acos", "acosh", "asin", "asinh", "atan", "atan2", "atanh", "ceil", "cos",
            "cosh", "exp", "expm1", "floor", "hypot", "log", "log10", "log1p", "max", "min", "pow",
            "round", "sin", "sinh", "sqrt", "tan", "tanh", "random", "trunc", "sign",
        ],
        "Number" => &[
            "parseInt",
            "parseFloat",
            "isInteger",
            "isNaN",
            "isFinite",
            "roundTo",
            "format",
        ],
        "Object" => &[
            "keys",
            "values",
            "entries",
            "get",
            "has",
            "assign",
            "fromEntries",
            "removeKey",
            "pick",
            "omit",
            "merge",
            "isEmpty",
        ],
        "Url" => &["encode", "decode"],
        _ => &[],
    }
}
pub(crate) fn method_name(class: &str, key: &str) -> Option<&'static str> {
    methods(class)
        .iter()
        .chain(methods("Value"))
        .copied()
        .find(|name| name.eq_ignore_ascii_case(key))
}
impl Value {
    pub fn method_name(&self, key: &str) -> Option<&'static str> {
        method_name(
            match self {
                Value::Array(_) | Value::Map(_) => "ArrayValue",
                Value::String(_) => "StringValue",
                Value::Number(_) => "NumberValue",
                Value::Date(_) => "DateTime",
                _ => "Value",
            },
            key,
        )
    }
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Reference(_)
                if self.type_id() == crate::constants::variable_type::vtFunction =>
            {
                "function"
            }
            Value::Bool(_) => "bool",
            Value::Null => "null",
            Value::Undefined => "undefined",
            Value::Void => "void",
            Value::Array(_) | Value::Map(_) => "array",
            Value::Number(_) => "number",
            Value::String(_) => "string",
            _ => "object",
        }
    }
}
/// Встроенный метод пространства имён, вызываемый из Rust.
pub struct BuiltinMethod<'a> {
    pub(crate) namespace: &'a str,
    pub name: &'static str,
}
impl BuiltinMethod<'_> {
    pub fn invoke(&self, ctx: &Context<'_>, args: &[Value]) -> Result<Value> {
        ctx.invoke_builtin(self.namespace, self.name, args)
    }
    /// Для адаптеров с динамическими аргументами сначала проверяет все типы.
    pub fn invoke_arguments(&self, ctx: &Context<'_>, args: &[&dyn Any]) -> Result<Value> {
        let values = args
            .iter()
            .map(|arg| {
                arg.downcast_ref::<Value>().cloned().ok_or_else(|| {
                    MslangError::new(
                        error_code::RuntimeError,
                        "Argument must be instance of StackVariable",
                    )
                })
            })
            .collect::<Result<Vec<_>>>()?;
        self.invoke(ctx, &values)
    }
}
