use crate::constants::error_code;
use crate::{MslangError, Result, Value};

#[derive(Clone, Debug)]
pub struct FunctionParameter {
    pub name: String,
    pub variable_type: Option<i32>,
    pub required: bool,
    pub passed_by_reference: bool,
    pub default: Option<Value>,
}
impl FunctionParameter {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            variable_type: None,
            required: false,
            passed_by_reference: false,
            default: None,
        }
    }
    pub fn check(&self, value: &Value) -> Result<()> {
        if self.variable_type.is_some_and(|t| t != value.type_id()) {
            return Err(MslangError::new(
                error_code::TypeMismatch,
                format!("Unexpected argument type for {}", self.name),
            ));
        }
        Ok(())
    }
    pub fn default_value(&self) -> Result<Option<Value>> {
        if let Some(value) = &self.default {
            if self.variable_type.is_none() {
                return Err(MslangError::new(
                    error_code::RuntimeError,
                    format!(
                        "Parameter \"{}\" has a default value but no type",
                        self.name
                    ),
                ));
            }
            self.check(value)?;
        }
        Ok(self.default.clone())
    }
}
#[derive(Clone, Debug, Default)]
pub struct FunctionSignature(pub Vec<FunctionParameter>);
impl FunctionSignature {
    pub fn required_count(&self) -> usize {
        self.0.iter().filter(|p| p.required).count()
    }
    pub(crate) fn arguments(&self, values: &[Value]) -> Result<Vec<Value>> {
        let mut args = values.to_vec();
        for (i, p) in self.0.iter().enumerate() {
            if let Some(v) = values.get(i) {
                p.check(v)?
            } else if let Some(default) = p.default_value()? {
                args.push(default)
            } else if p.required {
                return Err(MslangError::new(
                    error_code::RuntimeError,
                    format!("Missing argument {}", p.name),
                ));
            } else {
                args.push(Value::Null)
            }
        }
        Ok(args)
    }
}
