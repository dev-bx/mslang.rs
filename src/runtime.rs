use crate::constants::error_code;
use crate::syntax::Ast;
use crate::{MslangError, ParsedScript, Result};
#[cfg(not(target_arch = "wasm32"))]
use chrono::Utc;
use chrono::{DateTime, Datelike, Timelike};
use indexmap::IndexMap;
use serde_json::Value as J;
#[cfg(not(target_arch = "wasm32"))]
use std::time::{Duration, Instant};
use std::{collections::HashMap, rc::Rc, sync::Arc};

/// Платформенно-безопасные часы дедлайна (на `wasm32` `Instant::now()` паникует).
#[derive(Clone, Copy, Debug)]
struct RunClock(#[cfg(not(target_arch = "wasm32"))] Instant);

impl RunClock {
    fn now() -> Self {
        Self(
            #[cfg(not(target_arch = "wasm32"))]
            Instant::now(),
        )
    }

    fn exceeded(&self, limit_ms: u64) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            limit_ms != 0 && self.0.elapsed() >= Duration::from_millis(limit_ms)
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = limit_ms;
            false
        }
    }
}

fn default_random_seed() -> u32 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .subsec_nanos()
    }
    #[cfg(target_arch = "wasm32")]
    {
        0x9E37_79B9
    }
}

fn current_unix_timestamp() -> i64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        Utc::now().timestamp()
    }
    #[cfg(target_arch = "wasm32")]
    {
        0
    }
}

/// Значение с идентичностью в текущем исполнении (функция, класс или объект хоста).
#[derive(Clone, Debug)]
pub struct RuntimeReference {
    owner: Arc<()>,
    value: V,
    type_id: i32,
}
impl RuntimeReference {
    /// Возвращает идентификатор типа ссылки (`variable_type::vtFunction` / `vtObject`).
    pub fn type_id(&self) -> i32 {
        self.type_id
    }

    /// Возвращает имя встроенного пространства имён (`"DateTime"`, `"Math"` и др.), если ссылка указывает на него.
    pub fn native_name(&self) -> Option<&str> {
        match &self.value {
            V::Native(name) => Some(name.as_str()),
            _ => None,
        }
    }
}
impl PartialEq for RuntimeReference {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.owner, &other.owner) && self.value == other.value
    }
}

/// Значения, передаваемые между скриптом и приложением.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Void,
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Value>),
    Object(IndexMap<String, Value>),
    Map(IndexMap<String, Value>),
    Date(i64),
    Reference(RuntimeReference),
}
impl Value {
    fn allocated_size(&self) -> usize {
        match self {
            Self::String(s) => s.len(),
            Self::Array(a) => a.iter().fold(a.len().saturating_mul(16), |n, v| {
                n.saturating_add(v.allocated_size())
            }),
            Self::Object(m) | Self::Map(m) => {
                m.values().fold(m.len().saturating_mul(16), |n, v| {
                    n.saturating_add(v.allocated_size())
                })
            }
            _ => 0,
        }
    }
    pub fn type_id(&self) -> i32 {
        use crate::constants::variable_type::*;
        match self {
            Self::Undefined => vtUndefined,
            Self::Void => vtVoid,
            Self::Null => vtNull,
            Self::Number(_) => vtNumber,
            Self::String(_) => vtString,
            Self::Bool(_) => vtBoolean,
            Self::Array(_) | Self::Map(_) => vtArray,
            Self::Object(_) | Self::Date(_) => vtObject,
            Self::Reference(r) => r.type_id,
        }
    }
    /// Обновляет значение с сохранением объявленного типа.
    pub fn set_value(&mut self, value: Value) -> Result<()> {
        if self.type_id() != value.type_id() {
            return Err(MslangError::new(
                error_code::RuntimeError,
                format!(
                    "variable type {} expected {}",
                    value.type_name(),
                    self.type_name()
                ),
            ));
        }
        *self = value;
        Ok(())
    }
    pub fn as_number(&self) -> Option<f64> {
        match self {
            Self::Number(x) => Some(*x),
            Self::Bool(x) => Some(if *x { 1. } else { 0. }),
            Self::Null => Some(0.),
            Self::Undefined => Some(f64::NAN),
            _ => None,
        }
    }
    pub fn as_string(&self) -> Option<String> {
        Some(match self {
            Self::String(s) => s.clone(),
            Self::Void => String::new(),
            Self::Undefined => "undefined".into(),
            Self::Null => "null".into(),
            Self::Number(n) => number_string(*n),
            Self::Bool(v) => v.to_string(),
            _ => return None,
        })
    }
    pub fn from_json(v: &J) -> Self {
        match v {
            J::Null => Self::Null,
            J::Bool(x) => Self::Bool(*x),
            J::Number(x) => Self::Number(x.as_f64().unwrap()),
            J::String(x) => Self::String(x.clone()),
            J::Array(x) => Self::Array(x.iter().map(Self::from_json).collect()),
            J::Object(x) => Self::Object(
                x.iter()
                    .map(|(k, v)| (k.clone(), Self::from_json(v)))
                    .collect(),
            ),
        }
    }
    pub fn to_json(&self) -> J {
        match self {
            Self::Void | Self::Undefined | Self::Null => J::Null,
            Self::Bool(x) => (*x).into(),
            Self::Number(x) => {
                if x.fract() == 0.0 && x.abs() < 9_007_199_254_740_992.0 {
                    (*x as i64).into()
                } else {
                    J::from(*x)
                }
            }
            Self::String(x) => x.clone().into(),
            Self::Array(x) => J::Array(x.iter().map(Self::to_json).collect()),
            Self::Date(t) => (*t).into(),
            Self::Reference(_) => J::Null,
            Self::Map(x) | Self::Object(x) => J::Object(
                x.iter()
                    .filter(|(_, v)| v.type_id() != crate::constants::variable_type::vtFunction)
                    .map(|(k, v)| (k.clone(), v.to_json()))
                    .collect(),
            ),
        }
    }
}
/// Объект приложения. Хост управляет временем жизни и изменением полей.
pub trait HostObject {
    fn get(&self, key: &str) -> Result<Value>;
    fn set(&self, key: &str, _value: Value) -> Result<()> {
        Err(MslangError::new(
            error_code::RuntimeError,
            format!("Cannot set property {key}"),
        ))
    }
    fn call(&self, key: &str, _args: &[Value]) -> Result<Value> {
        Err(MslangError::new(
            error_code::UnknownName,
            format!("Unknown method {key}"),
        ))
    }
}
const LITERAL_BUILTIN_NAMES: &[&str] = &["true", "false", "null", "NaN", "Infinity"];
const BUILTIN_NAMES: &[&str] = &[
    "true", "false", "null", "NaN", "Infinity", "Math", "String", "Number", "Object", "Array",
    "JSON", "Hash", "Base64", "Url", "DateTime", "Error", "Env", "debug",
];
type Callback<'a> = Rc<dyn Fn(&[Value]) -> Result<Value> + 'a>;
pub struct Context<'a> {
    script: &'a ParsedScript,
    host_objects: HashMap<String, &'a dyn HostObject>,
    warnings: Vec<String>,
    last_run: Option<Vm<'a>>,
    vars: IndexMap<String, Value>,
    hosts: HashMap<String, Callback<'a>>,
    pub limit_steps: u64,
    pub limit_time_ms: u64,
    pub limit_alloc_bytes: u64,
    allocated: u64,
    config: IndexMap<String, Value>,
    pub now: Option<i64>,
    pub random_seed: Option<u32>,
    /// Регистрировать ли встроенные пространства имён (`Math`, `DateTime`, `JSON`, `Base64`, `Hash`, `Url`, `Object`, `Number`, `Array`, `String`, `Error`, `Env`, `debug`).
    pub register_const: bool,
}
impl<'a> Context<'a> {
    pub(crate) fn new(script: &'a ParsedScript) -> Self {
        Self {
            script,
            host_objects: HashMap::new(),
            warnings: vec![],
            last_run: None,
            vars: IndexMap::new(),
            hosts: HashMap::new(),
            limit_steps: 0,
            limit_time_ms: 0,
            limit_alloc_bytes: 0,
            allocated: 0,
            config: IndexMap::new(),
            now: None,
            random_seed: None,
            register_const: true,
        }
    }
    pub fn set_variable(&mut self, name: impl Into<String>, value: Value) {
        self.last_run = None;
        self.vars.insert(name.into(), value);
    }
    pub fn set_config(&mut self, key: &str, value: Value) {
        self.config.insert(key.into(), value);
    }
    pub fn timezone_offset_minutes(&self) -> Result<i64> {
        match self.config.get("timezone") {
            None => Ok(0),
            Some(Value::Number(n)) => Ok(*n as i64),
            Some(Value::String(s)) => parse_timezone(s),
            _ => Err(MslangError::new(
                error_code::RuntimeError,
                "Invalid timezone",
            )),
        }
    }

    /// Примитивное представление даты в часовой зоне этого контекста.
    pub fn date_to_primitive(&self, timestamp: i64) -> Result<Value> {
        let offset = self.timezone_offset_minutes()?;
        let local = offset
            .checked_mul(60)
            .and_then(|seconds| timestamp.checked_add(seconds))
            .and_then(|t| DateTime::from_timestamp(t, 0))
            .ok_or_else(|| MslangError::new(error_code::RuntimeError, "Date is out of range"))?;
        let sign = if offset < 0 { '-' } else { '+' };
        let minutes = offset.unsigned_abs();
        Ok(Value::String(format!(
            "{}{sign}{:02}:{:02}",
            local.format("%Y-%m-%dT%H:%M:%S"),
            minutes / 60,
            minutes % 60
        )))
    }
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }
    pub fn get_variable(&self, name: &str) -> Result<Option<Value>> {
        if let Some(vm) = &self.last_run
            && let Ok(v) = vm.lookup(0, name)
        {
            return vm.export(&v).map(Some);
        }
        Ok(self.vars.get(name).cloned())
    }
    pub fn set_host_object(&mut self, name: &str, object: &'a dyn HostObject) {
        self.host_objects.insert(name.into(), object);
    }
    fn registered(&self, name: &str) -> bool {
        let is_builtin = if self.register_const {
            BUILTIN_NAMES.contains(&name)
        } else {
            LITERAL_BUILTIN_NAMES.contains(&name)
        };
        self.hosts.contains_key(name)
            || self.host_objects.contains_key(name)
            || self.vars.contains_key(name)
            || is_builtin
    }
    fn check_name(&self, name: &str, replace: bool) -> Result<()> {
        if !replace && self.registered(name) {
            return Err(MslangError::new(
                error_code::DuplicateName,
                format!("Name \"{name}\" is already registered"),
            ));
        }
        Ok(())
    }
    pub fn register_value(&mut self, name: &str, value: Value, replace: bool) -> Result<()> {
        self.check_name(name, replace)?;
        self.hosts.remove(name);
        self.host_objects.remove(name);
        self.set_variable(name, value);
        Ok(())
    }
    pub fn allocated_bytes(&self) -> u64 {
        self.allocated
    }
    pub fn register_function(
        &mut self,
        name: &str,
        callback: impl Fn(&[Value]) -> Result<Value> + 'a,
    ) -> Result<()> {
        self.register_function_with(name, callback, false)
    }
    pub fn register_typed_function(
        &mut self,
        name: &str,
        signature: crate::FunctionSignature,
        f: impl Fn(&[Value]) -> Result<Value> + 'a,
    ) -> Result<()> {
        for p in &signature.0 {
            p.default_value()?;
        }
        self.register_function(name, move |v| f(&signature.arguments(v)?))
    }
    pub fn register_function_with(
        &mut self,
        name: &str,
        callback: impl Fn(&[Value]) -> Result<Value> + 'a,
        replace: bool,
    ) -> Result<()> {
        self.check_name(name, replace)?;
        self.vars.shift_remove(name);
        self.host_objects.remove(name);
        self.hosts.insert(name.into(), Rc::new(callback));
        Ok(())
    }
    pub fn builtin_method<'b>(
        &self,
        namespace: &'b str,
        name: &str,
    ) -> Option<crate::BuiltinMethod<'b>> {
        let name = crate::methods::methods(namespace)
            .iter()
            .copied()
            .find(|n| n.eq_ignore_ascii_case(name))?;
        Some(crate::BuiltinMethod { namespace, name })
    }
    pub(crate) fn invoke_builtin(
        &self,
        namespace: &str,
        name: &str,
        args: &[Value],
    ) -> Result<Value> {
        let mut vm = Vm::new(self)?;
        let args = args.iter().map(|v| vm.import(v)).collect::<Result<_>>()?;
        let v = vm
            .builtin(V::Native(namespace.into()), name, args)
            .map_err(|flow| match flow {
                Signal::Error(e) => e,
                _ => MslangError::new(error_code::RuntimeError, "Unexpected control flow"),
            })?;
        vm.export(&v)
    }
    /// Вызывает функцию, полученную из последнего исполнения этого контекста.
    pub fn invoke(&mut self, function: &Value, arguments: &[Value]) -> Result<Value> {
        let vm = self.last_run.as_mut().ok_or_else(|| {
            MslangError::new(error_code::RuntimeError, "Context has no active execution")
        })?;
        vm.stack = crate::StackBudget::new();
        vm.started = RunClock::now();
        let f = vm.import(function)?;
        let args = arguments
            .iter()
            .map(|v| vm.import(v))
            .collect::<Result<_>>()?;
        let result = vm.call(f, args, V::Null);
        self.allocated = vm.allocated;
        self.warnings.append(&mut vm.warnings);
        match result {
            Ok(v) => vm.export(&v),
            Err(Signal::Error(e)) => Err(e),
            Err(Signal::Throw(v)) => Err(MslangError::new(
                error_code::Thrown,
                format!("Uncaught {}", vm.string(&v)),
            )),
            Err(_) => Err(MslangError::new(
                error_code::RuntimeError,
                "Unexpected control flow",
            )),
        }
    }
    pub fn exec(&mut self) -> Result<Value> {
        let bytes = self
            .vars
            .values()
            .fold(0usize, |n, v| n.saturating_add(v.allocated_size())) as u64;
        if self.limit_alloc_bytes != 0 && bytes > self.limit_alloc_bytes {
            return Err(MslangError::new(
                error_code::AllocLimit,
                format!("Allocation limit [{}] exceeded", self.limit_alloc_bytes),
            ));
        }
        let mut vm = Vm::new(self)?;
        vm.allocated = bytes;
        let root = &self.script.ast.root;
        let result = if self.script.is_expression() {
            vm.eval(root, 0)
        } else {
            vm.function_body(root, 0)
        };
        let out = match result {
            Ok(_) if !self.script.is_expression() => Ok(Value::Void),
            Ok(v) | Err(Signal::Return(v)) => vm.export(&v),
            Err(Signal::Error(e)) => Err(e),
            Err(Signal::Throw(v)) => Err(MslangError::new(
                error_code::Thrown,
                format!("Uncaught {}", vm.string(&v)),
            )),
            Err(Signal::Break) => Err(MslangError::new(
                error_code::RuntimeError,
                "break invalid statement",
            )),
            Err(Signal::Continue) => Err(MslangError::new(
                error_code::RuntimeError,
                "continue invalid statement",
            )),
        };
        self.allocated = vm.allocated;
        self.warnings = std::mem::take(&mut vm.warnings);
        self.last_run = Some(vm);
        out
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum V {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Obj(usize),
    Fn(usize),
    Class(usize),
    Native(String),
    Host(String),
    Date(i64),
    Tdz,
}
impl V {
    pub fn numeric(&self) -> Run<f64> {
        if let V::Num(n) = self {
            Ok(*n)
        } else {
            Err(error(error_code::TypeMismatch, "Expected number"))
        }
    }
    pub fn type_name(&self) -> &str {
        match self {
            V::Bool(_) => "bool",
            V::Null => "null",
            _ => self.typename(),
        }
    }
    pub fn boolean(&self, place: &str) -> Run<bool> {
        if let V::Bool(b) = self {
            Ok(*b)
        } else {
            Err(error(
                error_code::NotBoolean,
                format!("Expected boolean in {place}, got {}", self.type_name()),
            ))
        }
    }
    pub fn typename(&self) -> &'static str {
        match self {
            V::Bool(_) => "boolean",
            V::Num(_) => "number",
            V::Str(_) => "string",
            V::Fn(_) | V::Native(_) | V::Class(_) => "function",
            _ => "object",
        }
    }
}
#[derive(Debug)]
pub(crate) enum Signal {
    Error(MslangError),
    Throw(V),
    Return(V),
    Break,
    Continue,
}
pub(crate) type Run<T> = std::result::Result<T, Signal>;
impl From<MslangError> for Signal {
    fn from(v: MslangError) -> Self {
        Self::Error(v)
    }
}
pub(crate) fn error(code: &str, msg: impl Into<String>) -> Signal {
    MslangError::new(code, msg).into()
}
pub(crate) fn arr(v: &Ast) -> &[Ast] {
    v.list().unwrap_or_default()
}
pub(crate) fn s(v: &Ast) -> &str {
    v.scalar().as_str().unwrap_or_default()
}
#[derive(Default)]
pub(crate) struct Object {
    pub list: bool,
    pub fields: IndexMap<String, V>,
    next_index: usize,
    pub class: Option<V>,
}
impl Object {
    pub fn numeric_key(key: &str) -> Option<i64> {
        key.parse::<i64>().ok().filter(|n| n.to_string() == key)
    }
    pub fn set_fields(&mut self, fields: IndexMap<String, V>) {
        self.next_index = fields
            .keys()
            .filter_map(|k| Self::numeric_key(k))
            .max()
            .and_then(|n| usize::try_from(n).ok())
            .map_or(0, |n| n.saturating_add(1));
        self.fields = fields;
    }
    pub fn insert(&mut self, key: String, value: V) {
        if let Some(i) = Self::numeric_key(&key).and_then(|n| usize::try_from(n).ok()) {
            self.next_index = self.next_index.max(i.saturating_add(1));
        }
        self.fields.insert(key, value);
    }
    pub fn push(&mut self, value: V) {
        self.fields.insert(self.next_index.to_string(), value);
        self.next_index = self.next_index.saturating_add(1);
    }
    pub fn pop(&mut self) -> V {
        if let Some((key, value)) = self.fields.pop() {
            if let Some(i) = Self::numeric_key(&key).and_then(|n| usize::try_from(n).ok())
                && Some(self.next_index) == i.checked_add(1)
            {
                self.next_index = i;
            }
            value
        } else {
            V::Null
        }
    }
    pub fn reindex(items: impl IntoIterator<Item = (String, V)>) -> IndexMap<String, V> {
        let mut next = 0;
        items
            .into_iter()
            .map(|(key, value)| {
                if Self::numeric_key(&key).is_some() {
                    let key = next.to_string();
                    next += 1;
                    (key, value)
                } else {
                    (key, value)
                }
            })
            .collect()
    }
}
struct Scope {
    parent: Option<usize>,
    vars: HashMap<String, (V, bool)>,
    function: bool,
    captured: bool,
}
#[derive(Clone)]
struct Function<'a> {
    node: &'a Ast,
    env: usize,
    owner: Option<usize>,
}
pub(crate) struct Vm<'a> {
    owner: Arc<()>,
    pub(crate) stack: crate::StackBudget,
    host_objects: HashMap<String, &'a dyn HostObject>,
    hosts: HashMap<String, Callback<'a>>,
    timezone: Result<i64>,
    config: IndexMap<String, Value>,
    now: Option<i64>,
    limit_alloc_bytes: u64,
    limit_steps: u64,
    limit_time_ms: u64,
    scopes: Vec<Scope>,
    pub objects: Vec<Object>,
    functions: Vec<Function<'a>>,
    classes: Vec<(&'a Ast, usize)>,
    steps: u64,
    allocated: u64,
    started: RunClock,
    depth: usize,
    pub random_state: u32,
    warnings: Vec<String>,
}
impl<'a> Vm<'a> {
    pub fn offset(&self) -> i64 {
        self.timezone
            .as_ref()
            .copied()
            .unwrap_or(0)
            .saturating_mul(60)
    }
    fn new(ctx: &Context<'a>) -> Result<Self> {
        let timezone = ctx.timezone_offset_minutes();
        let mut v = Self {
            owner: Arc::new(()),
            stack: crate::StackBudget::new(),
            timezone,
            config: ctx.config.clone(),
            host_objects: ctx.host_objects.clone(),
            hosts: ctx.hosts.clone(),
            now: ctx.now,
            limit_time_ms: ctx.limit_time_ms,
            limit_steps: ctx.limit_steps,
            limit_alloc_bytes: ctx.limit_alloc_bytes,
            scopes: vec![],
            objects: vec![],
            functions: vec![],
            classes: vec![],
            steps: 0,
            allocated: 0,
            warnings: vec![],
            started: RunClock::now(),
            depth: 0,
            random_state: ctx.random_seed.unwrap_or_else(default_random_seed),
        };
        v.scope(None, true);
        if ctx.register_const {
            for n in [
                "Math", "String", "Number", "Object", "Array", "JSON", "Hash", "Base64", "Url",
                "DateTime", "Error", "Env", "debug",
            ] {
                v.define(0, n, V::Native(n.into()), true)
            }
        }
        for (k, val) in [
            ("null", V::Null),
            ("true", V::Bool(true)),
            ("false", V::Bool(false)),
        ] {
            v.define(0, k, val, true)
        }
        v.define(0, "NaN", V::Num(f64::NAN), true);
        v.define(0, "Infinity", V::Num(f64::INFINITY), true);
        v.config
            .entry("timezone".into())
            .or_insert(Value::Number(0.));
        for (k, val) in &ctx.vars {
            let val = v.import(val)?;
            v.define(0, k, val, false)
        }
        for k in ctx.host_objects.keys() {
            v.define(0, k, V::Host(k.clone()), false)
        }
        for k in ctx.hosts.keys() {
            v.define(0, k, V::Native(k.clone()), true)
        }
        Ok(v)
    }
    fn scope(&mut self, parent: Option<usize>, function: bool) -> usize {
        self.scopes.push(Scope {
            parent,
            vars: HashMap::new(),
            function,
            captured: false,
        });
        self.scopes.len() - 1
    }
    fn capture(&mut self, mut env: usize) {
        loop {
            if self.scopes[env].captured {
                break;
            }
            self.scopes[env].captured = true;
            if let Some(p) = self.scopes[env].parent {
                env = p
            } else {
                break;
            }
        }
    }
    fn release(&mut self, id: usize) {
        if id + 1 == self.scopes.len() && !self.scopes[id].captured {
            self.scopes.pop();
        }
    }
    fn define(&mut self, scope: usize, k: &str, v: V, constant: bool) {
        self.scopes[scope].vars.insert(k.into(), (v, constant));
    }
    fn binding(&self, mut env: usize, k: &str) -> Option<usize> {
        loop {
            if self.scopes[env].vars.contains_key(k) {
                return Some(env);
            }
            env = self.scopes[env].parent?
        }
    }
    fn lookup(&self, env: usize, k: &str) -> Run<V> {
        let id = self
            .binding(env, k)
            .ok_or_else(|| error(error_code::UnknownName, format!("variable not defined {k}")))?;
        let v = &self.scopes[id].vars[k].0;
        if v == &V::Tdz {
            return Err(error(
                error_code::RuntimeError,
                format!("Cannot access '{k}' before initialization"),
            ));
        }
        Ok(v.clone())
    }
    pub fn check_allocation(&self, n: usize) -> Run<()> {
        let limit = self.limit_alloc_bytes;
        if n > isize::MAX as usize
            || (limit != 0 && self.allocated.saturating_add(n as u64) > limit)
        {
            return Err(error(
                error_code::AllocLimit,
                format!("Allocation limit [{limit}] exceeded"),
            ));
        }
        Ok(())
    }
    pub fn allocate(&mut self, n: usize) -> Run<()> {
        self.check_allocation(n)?;
        self.allocated = self.allocated.saturating_add(n as u64);
        Ok(())
    }
    pub fn import_result(&mut self, v: &Value) -> Run<V> {
        self.allocate(v.allocated_size())?;
        Ok(self.import(v)?)
    }
    pub(crate) fn tick(&mut self) -> Run<()> {
        self.steps += 1;
        let limit = self.limit_steps;
        if limit != 0 && self.steps > limit {
            return Err(error(
                error_code::StepLimit,
                format!("Execution limit [{limit}] exceeded"),
            ));
        }
        let ms = self.limit_time_ms;
        if self.started.exceeded(ms) {
            return Err(error(
                error_code::TimeLimit,
                format!("Execution time limit [{ms}] exceeded"),
            ));
        }
        Ok(())
    }
    pub fn object(&mut self, list: bool, fields: IndexMap<String, V>) -> V {
        let id = self.objects.len();
        let mut object = Object {
            list,
            ..Object::default()
        };
        object.set_fields(fields);
        self.objects.push(object);
        V::Obj(id)
    }
    pub fn list(&mut self, vals: Vec<V>) -> Run<V> {
        self.allocate(vals.len().saturating_mul(16))?;
        Ok(self.object(
            true,
            vals.into_iter()
                .enumerate()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        ))
    }
    pub fn import(&mut self, v: &Value) -> Result<V> {
        Ok(match v {
            Value::Void | Value::Undefined | Value::Null => V::Null,
            Value::Bool(x) => V::Bool(*x),
            Value::Number(x) => V::Num(*x),
            Value::String(x) => V::Str(x.clone()),
            Value::Array(a) => {
                let fields = a
                    .iter()
                    .enumerate()
                    .map(|(k, v)| Ok((k.to_string(), self.import(v)?)))
                    .collect::<Result<_>>()?;
                self.object(true, fields)
            }
            Value::Reference(r) => {
                if !Arc::ptr_eq(&self.owner, &r.owner) {
                    return Err(MslangError::new(
                        error_code::RuntimeError,
                        "Value belongs to another execution",
                    ));
                }
                r.value.clone()
            }
            Value::Date(t) => V::Date(*t),
            Value::Map(a) | Value::Object(a) => {
                let fields = a
                    .iter()
                    .map(|(k, v)| Ok((k.clone(), self.import(v)?)))
                    .collect::<Result<_>>()?;
                self.object(matches!(v, Value::Map(_)), fields)
            }
        })
    }
    pub fn export(&self, v: &V) -> Result<Value> {
        self.convert(v, &mut vec![])
    }
    fn convert(&self, v: &V, seen: &mut Vec<usize>) -> Result<Value> {
        Ok(match v {
            V::Bool(b) => Value::Bool(*b),
            V::Num(n) => Value::Number(*n),
            V::Str(s) => Value::String(s.clone()),
            V::Date(t) => Value::Date(*t),
            V::Obj(id) => {
                if seen.contains(id) || seen.len() > 256 || self.stack.exhausted() {
                    return Err(MslangError::new(
                        error_code::RuntimeError,
                        "Cannot export recursive value",
                    ));
                }
                seen.push(*id);
                let ob = &self.objects[*id];
                let value = if ob.list
                    && ob
                        .fields
                        .keys()
                        .enumerate()
                        .all(|(i, k)| k == &i.to_string())
                {
                    Value::Array(
                        ob.fields
                            .values()
                            .map(|v| self.convert(v, seen))
                            .collect::<Result<_>>()?,
                    )
                } else {
                    if ob.list {
                        let v = Value::Map(
                            ob.fields
                                .iter()
                                .map(|(k, v)| Ok((k.clone(), self.convert(v, seen)?)))
                                .collect::<Result<_>>()?,
                        );
                        seen.pop();
                        return Ok(v);
                    }
                    let mut fields: Vec<_> = ob.fields.iter().collect();
                    fields.sort_by_key(|(k, _)| {
                        k.parse::<u32>()
                            .ok()
                            .filter(|n| n.to_string() == **k)
                            .unwrap_or(u32::MAX)
                    });
                    Value::Object(
                        fields
                            .into_iter()
                            .map(|(k, v)| Ok((k.clone(), self.convert(v, seen)?)))
                            .collect::<Result<_>>()?,
                    )
                };
                seen.pop();
                value
            }
            V::Null | V::Tdz => Value::Null,
            other => Value::Reference(RuntimeReference {
                owner: self.owner.clone(),
                value: other.clone(),
                type_id: if self.typeof_name(other) == "function" {
                    crate::constants::variable_type::vtFunction
                } else {
                    crate::constants::variable_type::vtObject
                },
            }),
        })
    }
    fn typeof_name(&self, v: &V) -> &'static str {
        match v {
            V::Native(name)
                if BUILTIN_NAMES.contains(&name.as_str())
                    && !self.hosts.contains_key(name)
                    && !matches!(name.as_str(), "debug" | "Error") =>
            {
                "object"
            }
            _ => v.typename(),
        }
    }
    pub fn string(&self, v: &V) -> String {
        self.stringify(v, &mut vec![])
    }
    fn stringify(&self, v: &V, seen: &mut Vec<usize>) -> String {
        match v {
            V::Str(s) => s.clone(),
            V::Num(n) => number_string(*n),
            V::Bool(b) => b.to_string(),
            V::Null => "null".into(),
            V::Obj(id) if self.objects[*id].list => {
                if seen.contains(id) || seen.len() > 128 || self.stack.exhausted() {
                    return String::new();
                }
                seen.push(*id);
                let out = self.objects[*id]
                    .fields
                    .values()
                    .map(|x| {
                        if x == &V::Null {
                            String::new()
                        } else {
                            self.stringify(x, seen)
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                seen.pop();
                out
            }
            V::Obj(id) => if self.objects[*id].class.is_some() {
                "[object]"
            } else {
                "[object Object]"
            }
            .into(),
            V::Date(t) => DateTime::from_timestamp(t.saturating_add(self.offset()), 0)
                .map(|d| d.format("%Y-%m-%d %H:%M:%S").to_string())
                .unwrap_or_default(),
            _ => v.typename().into(),
        }
    }
    fn function(&mut self, node: &'a Ast, env: usize, owner: Option<usize>) -> V {
        self.capture(env);
        self.functions.push(Function { node, env, owner });
        V::Fn(self.functions.len() - 1)
    }
    fn function_body(&mut self, body: &'a Ast, env: usize) -> Run<V> {
        let mut pending = vec![body];
        while let Some(node) = pending.pop() {
            if let Some(nodes) = node.list() {
                pending.extend(nodes.iter());
                continue;
            }
            match node.kind() {
                "VariableDeclaration" if node["kind"].scalar() == "var" => {
                    self.scopes[env]
                        .vars
                        .entry(s(&node["name"]).into())
                        .or_insert((V::Null, false));
                }
                "Block" | "For" | "While" | "ForOf" | "If" | "Try" | "Switch" | "Case"
                | "SwitchCase" => {
                    for key in [
                        "body",
                        "init",
                        "consequent",
                        "alternate",
                        "block",
                        "handler",
                        "finalizer",
                        "cases",
                    ] {
                        if let Some(child) = node.get(key) {
                            pending.push(child);
                        }
                    }
                }
                _ => {}
            }
        }
        self.seq(body, env)
    }
    fn seq(&mut self, body: &'a Ast, env: usize) -> Run<V> {
        for n in arr(body) {
            match n.kind() {
                "FunctionDeclaration" => {
                    let v = self.function(n, env, None);
                    self.define(env, s(&n["name"]), v, true)
                }
                "ClassDeclaration" => {
                    let id = self.classes.len();
                    self.capture(env);
                    self.classes.push((n, env));
                    self.define(env, s(&n["name"]), V::Class(id), true)
                }
                "VariableDeclaration" => {
                    let mut target = env;
                    let var = n["kind"].scalar() == "var";
                    if var {
                        while !self.scopes[target].function {
                            target = self.scopes[target].parent.unwrap()
                        }
                    }
                    self.scopes[target]
                        .vars
                        .entry(s(&n["name"]).to_string())
                        .or_insert((if var { V::Null } else { V::Tdz }, false));
                }
                _ => {}
            }
        }
        for n in arr(body) {
            self.eval(n, env)?;
        }
        Ok(V::Null)
    }
    fn values(&mut self, nodes: &'a Ast, env: usize) -> Run<Vec<V>> {
        let mut out = vec![];
        for n in arr(nodes) {
            if n.kind() == "Spread" {
                let V::Obj(id) = self.eval(&n["argument"], env)? else {
                    return Err(error(error_code::TypeMismatch, "Expected array"));
                };
                out.extend(self.objects[id].fields.values().cloned())
            } else {
                out.push(self.eval(n, env)?);
            }
        }
        Ok(out)
    }
    fn target(&mut self, n: &'a Ast, env: usize) -> Run<(Option<V>, String)> {
        if n.kind() == "Identifier" {
            return Ok((None, s(&n["name"]).into()));
        }
        if n.kind() != "Member" {
            return Err(error(error_code::RuntimeError, "Invalid assignment target"));
        }
        let v = self.eval(&n["object"], env)?;
        let k = if n["computed"].scalar() == true {
            let p = self.eval(&n["property"], env)?;
            self.string(&p)
        } else {
            s(&n["property"]).into()
        };
        Ok((Some(v), k))
    }
    fn write(&mut self, obj: Option<V>, k: String, value: V, env: usize) -> Run<()> {
        match obj {
            None => {
                let id = self
                    .binding(env, &k)
                    .unwrap_or(if self.depth > 0 { 0 } else { env });
                if self.scopes[id]
                    .vars
                    .get(&k)
                    .is_some_and(|(v, c)| *c || *v == V::Tdz)
                {
                    return Err(error(
                        error_code::RuntimeError,
                        format!("Cannot override constant {k}"),
                    ));
                }
                self.define(id, &k, value, false)
            }
            Some(V::Host(name)) => self.host_objects[&name].set(&k, self.export(&value)?)?,
            Some(V::Native(ref name)) if name == "Env" => {}
            Some(V::Str(_)) if k == "length" => {}
            Some(V::Obj(id)) => {
                if k == "length" && self.objects[id].list {
                    let n = value.numeric()?;
                    if n < 0.0 || n.fract() != 0.0 {
                        return Err(error(error_code::RuntimeError, "Invalid array length"));
                    }
                    let n = n as usize;
                    let len = self.objects[id].fields.len();
                    self.allocate(n.saturating_sub(len).saturating_mul(16))?;
                    let object = &mut self.objects[id];
                    if n < len {
                        let fields = std::mem::take(&mut object.fields);
                        object.set_fields(Object::reindex(fields.into_iter().take(n)));
                    } else {
                        for _ in len..n {
                            object.push(V::Null);
                        }
                    }
                } else {
                    self.objects[id].insert(k, value);
                }
            }
            _ => return Err(error(error_code::RuntimeError, "Cannot set offset")),
        }
        Ok(())
    }
    pub fn get(&self, object: &V, key: &str) -> V {
        match object {
            V::Native(n) if n == "Env" => match self.config.get(key) {
                Some(Value::String(s)) => V::Str(s.clone()),
                Some(Value::Bool(b)) => V::Bool(*b),
                Some(Value::Number(n)) => V::Num(*n),
                _ => V::Null,
            },
            V::Native(n) if n == "Math" => {
                use std::f64::consts::*;
                V::Num(match key {
                    "PI" => PI,
                    "E" => E,
                    "LN10" => LN_10,
                    "LN2" => LN_2,
                    "LOG10E" => LOG10_E,
                    "LOG2E" => LOG2_E,
                    "SQRT1_2" => FRAC_1_SQRT_2,
                    "SQRT2" => SQRT_2,
                    _ => return V::Null,
                })
            }
            V::Native(n) if n == "DateTime" && matches!(key, "Today" | "Now") => {
                let ts = self.now.unwrap_or_else(current_unix_timestamp);
                let off = self.offset();
                V::Date(if key == "Today" {
                    ts.saturating_add(off)
                        .div_euclid(86400)
                        .saturating_mul(86400)
                        .saturating_sub(off)
                } else {
                    ts
                })
            }
            V::Date(ts) => {
                let Some(d) = DateTime::from_timestamp(ts.saturating_add(self.offset()), 0) else {
                    return V::Null;
                };
                V::Num(match key {
                    "Year" => d.year() as f64,
                    "Month" => d.month() as f64,
                    "Day" => d.day() as f64,
                    "Hour" => d.hour() as f64,
                    "Minute" => d.minute() as f64,
                    "DayOfWeek" => d.weekday().num_days_from_sunday() as f64,
                    "Time" => d.num_seconds_from_midnight() as f64,
                    _ => return V::Null,
                })
            }
            V::Num(n) if key == "isNaN" => V::Bool(n.is_nan()),
            V::Num(n) if key == "isFinite" => V::Bool(n.is_finite()),
            V::Obj(i) => {
                let o = &self.objects[*i];
                if key == "length" && o.list {
                    V::Num(o.fields.len() as f64)
                } else {
                    o.fields.get(key).cloned().unwrap_or(V::Null)
                }
            }
            V::Str(_) if key.eq_ignore_ascii_case("trim") => V::Native("String.trim".into()),
            V::Str(v) if key == "length" => V::Num(v.chars().count() as f64),
            V::Str(v) => key
                .parse::<usize>()
                .ok()
                .and_then(|i| v.chars().nth(i))
                .map(|c| V::Str(c.to_string()))
                .unwrap_or(V::Null),
            _ => V::Null,
        }
    }
    fn read(&mut self, obj: &Option<V>, k: &str, env: usize) -> Run<V> {
        if matches!(obj, Some(V::Date(_))) || matches!(obj,Some(V::Native(n))if n=="DateTime") {
            self.timezone.clone()?;
        }
        if let Some(V::Host(name)) = obj {
            let val = self.host_objects[name].get(k)?;
            self.import_result(&val)
        } else if let Some(obj) = obj {
            Ok(self.get(obj, k))
        } else {
            self.lookup(env, k)
        }
    }
    fn parent(&self, class: usize) -> Run<Option<V>> {
        let (n, e) = self.classes[class];
        if n["superClass"].is_null() {
            Ok(None)
        } else {
            self.lookup(e, s(&n["superClass"])).map(Some).map_err(|_| {
                error(
                    error_code::RuntimeError,
                    format!("Unknown parent class \"{}\"", s(&n["superClass"])),
                )
            })
        }
    }
    fn method(&mut self, mut class: Option<V>, name: &str) -> Run<Option<V>> {
        for _ in 0..100 {
            match class {
                Some(V::Class(id)) => {
                    let (n, env) = self.classes[id];
                    if let Some(m) = arr(&n["methods"])
                        .iter()
                        .find(|m| m["name"].scalar() == name)
                    {
                        return Ok(Some(self.function(m, env, Some(id))));
                    }
                    class = self.parent(id)?
                }
                Some(V::Fn(id)) if name == "constructor" => return Ok(Some(V::Fn(id))),
                Some(V::Native(ref k)) if k == "Error" && name == "constructor" => {
                    return Ok(Some(V::Native("Error".into())));
                }
                _ => return Ok(None),
            }
        }
        Err(error(error_code::RuntimeError, "Circular class hierarchy"))
    }
    pub fn call(&mut self, f: V, args: Vec<V>, this: V) -> Run<V> {
        if self.depth >= 96 {
            return Err(error(
                error_code::RuntimeError,
                "Maximum call depth exceeded",
            ));
        }
        match f {
            V::Fn(id) => {
                let f = self.functions[id].clone();
                let env = self.scope(Some(f.env), true);
                self.depth += 1;
                let result = self.call_body(&f, env, this, args);
                self.depth -= 1;
                self.release(env);
                match result {
                    Err(Signal::Return(v)) => Ok(v),
                    r => r,
                }
            }
            V::Native(n) if self.hosts.contains_key(&n) => {
                let a = args
                    .iter()
                    .map(|v| self.export(v))
                    .collect::<Result<Vec<_>>>()?;
                let r = self.hosts[&n](&a)?;
                self.import_result(&r)
            }
            V::Native(n) if n == "debug" => {
                eprintln!(
                    "{}",
                    args.iter()
                        .map(|v| self.string(v))
                        .collect::<Vec<_>>()
                        .join(" ")
                );
                Ok(V::Null)
            }
            V::Native(n) if n == "String.trim" => Err(error(
                error_code::RuntimeError,
                "Trim called on null or undefined",
            )),
            V::Native(n) if n == "Error" => {
                self.write(
                    Some(this.clone()),
                    "message".into(),
                    args.first().cloned().unwrap_or(V::Str(String::new())),
                    0,
                )?;
                self.write(Some(this), "name".into(), V::Str("Error".into()), 0)?;
                Ok(V::Null)
            }
            _ => Err(error(error_code::NotCallable, "Value is not callable")),
        }
    }
    fn call_body(&mut self, f: &Function<'a>, env: usize, this: V, args: Vec<V>) -> Run<V> {
        let n = f.node;
        if n["arrow"].scalar() != true {
            self.define(env, "this", this, false)
        }
        if let Some(id) = f.owner
            && n["name"].scalar() == "constructor"
            && self.parent(id)?.is_some()
        {
            self.define(env, "#beforeSuper", V::Bool(true), false)
        }
        if let Some(id) = f.owner {
            if n["name"].scalar() != "constructor" || self.parent(id)?.is_none() {
                self.define(env, "#beforeSuper", V::Bool(false), false)
            }
            self.define(env, "#owner", V::Class(id), true)
        }
        let params = arr(&n["params"]);
        if args.len() > params.len() && !params.last().is_some_and(|p| p["rest"].scalar() == true) {
            self.warnings.push(format!(
                "Function {} received {} arguments, expected at most {}",
                s(&n["name"]),
                args.len(),
                params.len()
            ))
        }
        for (i, p) in params.iter().enumerate() {
            let v = if p["rest"].scalar() == true {
                self.list(args.get(i..).unwrap_or_default().to_vec())?
            } else if let Some(v) = args.get(i) {
                v.clone()
            } else if !p["default"].is_null() {
                self.eval(&p["default"], env)?
            } else {
                return Err(error(error_code::RuntimeError, "Missing required argument"));
            };
            self.define(env, s(&p["name"]), v, false)
        }
        self.function_body(&n["body"], env)
    }
    fn call_method(&mut self, obj: V, k: &str, args: Vec<V>) -> Run<V> {
        if matches!(&obj, V::Date(_)) || matches!(&obj,V::Native(n)if n=="DateTime") {
            self.timezone.clone()?;
        }
        if let V::Host(name) = &obj {
            let args = args
                .iter()
                .map(|v| self.export(v))
                .collect::<Result<Vec<_>>>()?;
            let v = self.host_objects[name].call(k, &args)?;
            return self.import_result(&v);
        }
        let v = self.get(&obj, k);
        if matches!(&v,V::Native(n)if n=="String.trim") {
            return self.builtin(obj, k, args);
        }
        if v != V::Null {
            return self.call(v, args, obj);
        }
        if let V::Obj(id) = obj
            && let Some(f) = self.method(self.objects[id].class.clone(), k)?
        {
            return self.call(f, args, obj);
        }
        self.builtin(obj, k, args)
    }
    // Отложенные операции держат левый операнд, пока вычисляется правый.
    // Сокращённые операции помещают в стек только выбранную ветвь.
    fn eval(&mut self, root: &'a Ast, env: usize) -> Run<V> {
        if self.stack.exhausted() {
            return Err(MslangError::new(
                error_code::RuntimeError,
                "Maximum execution depth exceeded",
            )
            .at_node(root)
            .into());
        }
        if !matches!(
            root.kind(),
            "Binary" | "Unary" | "Conditional" | "If" | "Logical"
        ) {
            return self.tick().and_then(|_| self.eval_node(root, env)).map_err(
                |flow| match flow {
                    Signal::Error(e) => Signal::Error(e.at_node(root)),
                    other => other,
                },
            );
        }
        enum Frame<'n> {
            Visit(&'n Ast),
            Binary(&'n Ast),
            Unary(&'n Ast),
            Select(&'n Ast),
            Logical(&'n Ast),
            RequireBool(&'n Ast),
        }
        let mut frames = vec![Frame::Visit(root)];
        let mut values = Vec::new();
        while let Some(frame) = frames.pop() {
            let n = match frame {
                Frame::Visit(n)
                | Frame::Binary(n)
                | Frame::Unary(n)
                | Frame::Select(n)
                | Frame::Logical(n)
                | Frame::RequireBool(n) => n,
            };
            let located = |flow: Signal| match flow {
                Signal::Error(e) => Signal::Error(e.at_node(n)),
                other => other,
            };
            match frame {
                Frame::Visit(_) => {
                    self.tick().map_err(located)?;
                    match n.kind() {
                        "Binary" if n["operator"].scalar() != "instanceof" => {
                            frames.push(Frame::Binary(n));
                            frames.push(Frame::Visit(&n["right"]));
                            frames.push(Frame::Visit(&n["left"]));
                        }
                        "Unary" => {
                            frames.push(Frame::Unary(n));
                            frames.push(Frame::Visit(&n["argument"]));
                        }
                        "Conditional" | "If" => {
                            frames.push(Frame::Select(n));
                            frames.push(Frame::Visit(&n["test"]));
                        }
                        "Logical" => {
                            frames.push(Frame::Logical(n));
                            frames.push(Frame::Visit(&n["left"]));
                        }
                        _ => values.push(self.eval_node(n, env).map_err(located)?),
                    }
                }
                Frame::Binary(_) => {
                    let b = values.pop().unwrap();
                    let a = values.pop().unwrap();
                    values.push(self.binary(s(&n["operator"]), a, b).map_err(located)?);
                }
                Frame::Unary(_) => {
                    let v = values.pop().unwrap();
                    let op = s(&n["operator"]);
                    let result = match op {
                        "!" => V::Bool(!v.boolean("!").map_err(located)?),
                        "typeof" => V::Str(self.typeof_name(&v).into()),
                        "-" | "+" => {
                            let number = v.numeric().map_err(|_| {
                                located(error(
                                    error_code::TypeMismatch,
                                    format!("Operator {op} is not defined for {}", v.type_name()),
                                ))
                            })?;
                            V::Num(if op == "-" { -number } else { number })
                        }
                        _ => unreachable!(),
                    };
                    values.push(result);
                }
                Frame::Select(_) => {
                    let v = values.pop().unwrap();
                    let yes = v
                        .boolean(if n.kind() == "If" { "if" } else { "?:" })
                        .map_err(located)?;
                    frames.push(Frame::Visit(
                        &n[if yes { "consequent" } else { "alternate" }],
                    ));
                }
                Frame::Logical(_) => {
                    let op = s(&n["operator"]);
                    let v = values.last().unwrap();
                    let right = if op == "??" {
                        *v == V::Null
                    } else {
                        v.boolean(op).map_err(located)? == (op == "&&")
                    };
                    if right {
                        values.pop();
                        if op != "??" {
                            frames.push(Frame::RequireBool(n));
                        }
                        frames.push(Frame::Visit(&n["right"]));
                    }
                }
                Frame::RequireBool(_) => {
                    values
                        .last()
                        .unwrap()
                        .boolean(s(&n["operator"]))
                        .map_err(located)?;
                }
            }
        }
        Ok(values.pop().unwrap())
    }
    fn eval_node(&mut self, n: &'a Ast, env: usize) -> Run<V> {
        let out = match n.kind() {
            "" | "FunctionDeclaration" | "ClassDeclaration" => V::Null,
            "Literal" => {
                if let Some(text) = n["value"].scalar().as_str() {
                    self.allocate(text.len())?;
                }
                self.import(&Value::from_json(n["value"].scalar()))?
            }
            "This" => {
                if self.lookup(env, "#beforeSuper").ok() == Some(V::Bool(true)) {
                    return Err(error(
                        error_code::RuntimeError,
                        "Must call super constructor before accessing this",
                    ));
                }
                match self.lookup(env, "this") {
                    Ok(v) if v != V::Null => v,
                    _ => return Err(error(error_code::RuntimeError, "'this' is not available")),
                }
            }
            "Identifier" => self.lookup(env, s(&n["name"]))?,
            "ExpressionStatement" => self.eval(&n["expression"], env)?,
            "Function" => self.function(n, env, None),
            "Member" => {
                let (o, k) = self.target(n, env)?;
                if n["computed"].scalar() == true && matches!(o, Some(V::Num(_) | V::Bool(_))) {
                    return Err(error(error_code::RuntimeError, "Cannot read offset"));
                }
                self.read(&o, &k, env)?
            }
            "Return" => return Err(Signal::Return(self.eval(&n["argument"], env)?)),
            "Throw" => return Err(Signal::Throw(self.eval(&n["argument"], env)?)),
            "Break" => return Err(Signal::Break),
            "Continue" => return Err(Signal::Continue),
            "Block" => {
                let local = self.scope(Some(env), false);
                let result = self.seq(&n["body"], local);
                self.release(local);
                result?
            }
            "VariableDeclaration" => return self.eval_declaration(n, env),
            "Exists" => match self.eval(&n["argument"], env) {
                Ok(v) => V::Bool(v != V::Null),
                Err(Signal::Error(e))
                    if e.code == "UnknownName" && n["argument"].kind() == "Identifier" =>
                {
                    V::Bool(false)
                }
                Err(e) => return Err(e),
            },
            "Binary" => {
                let a = self.eval(&n["left"], env)?;
                let b = self.eval(&n["right"], env).map_err(|err| {
                    if n["operator"].scalar() == "instanceof"
                        && matches!(&err,Signal::Error(e)if e.code=="UnknownName")
                    {
                        error(
                            error_code::UnknownName,
                            format!("Unknown class \"{}\" in instanceof", s(&n["right"]["name"])),
                        )
                    } else {
                        err
                    }
                })?;
                self.binary(s(&n["operator"]), a, b)?
            }
            "Assignment" | "Update" => return self.eval_assignment(n, env),
            "Array" => return self.eval_array(n, env),
            "Object" => return self.eval_object(n, env),
            "Call" => return self.eval_call_node(n, env),
            "New" => return self.eval_new(n, env),
            "SuperCall" => return self.eval_super(n, env),
            "Try" => return self.eval_try(n, env),
            "Switch" => return self.eval_switch(n, env),
            "While" | "For" | "ForOf" => return self.eval_loop(n, env),
            _ => {
                return Err(error(
                    error_code::RuntimeError,
                    format!("Unknown AST node {}", n.kind()),
                ));
            }
        };
        Ok(out)
    }
    fn eval_declaration(&mut self, n: &'a Ast, env: usize) -> Run<V> {
        let result = {
            let v = self.eval(&n["init"], env)?;
            let mut target = env;
            if n["kind"].scalar() != "var"
                && self.scopes[target]
                    .vars
                    .get(s(&n["name"]))
                    .is_some_and(|(v, _)| *v != V::Tdz)
            {
                return Err(error(
                    error_code::RuntimeError,
                    format!(
                        "Identifier '{}' has already been declared in this block",
                        s(&n["name"])
                    ),
                ));
            }
            if n["kind"].scalar() == "var" {
                while !self.scopes[target].function {
                    target = self.scopes[target].parent.unwrap()
                }
            }
            self.define(target, s(&n["name"]), v, n["kind"].scalar() == "const");
            V::Null
        };
        Ok(result)
    }
    fn eval_assignment(&mut self, n: &'a Ast, env: usize) -> Run<V> {
        let result = {
            let update = n.kind() == "Update";
            let (o, k) = self.target(&n[if update { "argument" } else { "target" }], env)?;
            let op = s(&n["operator"]);
            let old = if op == "=" {
                V::Null
            } else {
                self.read(&o, &k, env)?
            };
            if update && !matches!(old, V::Num(_)) {
                return Err(error(
                    error_code::TypeMismatch,
                    format!("Operator {op} is not defined for {}", old.type_name()),
                ));
            }
            let rhs = if update {
                V::Num(1.)
            } else {
                self.eval(&n["value"], env)?
            };
            let val = if op == "=" {
                rhs
            } else {
                self.binary(&op[..1], old.clone(), rhs)?
            };
            self.write(o, k, val.clone(), env)?;
            if update && n["prefix"].scalar() == false {
                old
            } else {
                val
            }
        };
        Ok(result)
    }
    fn eval_array(&mut self, n: &'a Ast, env: usize) -> Run<V> {
        let result = {
            let mut fields = IndexMap::new();
            let mut i = 0usize;
            for e in arr(&n["elements"]) {
                match e.kind() {
                    "Spread" => {
                        let V::Obj(id) = self.eval(&e["argument"], env)? else {
                            return Err(error(error_code::TypeMismatch, "Expected array"));
                        };
                        for (k, v) in &self.objects[id].fields {
                            let key = if k.parse::<usize>().is_ok() {
                                i += 1;
                                (i - 1).to_string()
                            } else {
                                k.clone()
                            };
                            fields.insert(key, v.clone());
                        }
                    }
                    "KeyedElement" => {
                        let k = self.eval(&e["key"], env)?;
                        if !matches!(k, V::Str(_) | V::Num(_)) {
                            return Err(error(
                                error_code::RuntimeError,
                                "array key must be number or string",
                            ));
                        }
                        let k = self.string(&k);
                        if let Ok(j) = k.parse::<usize>() {
                            i = i.max(j.saturating_add(1))
                        }
                        fields.insert(k, self.eval(&e["value"], env)?);
                    }
                    _ => {
                        let mut v = self.eval(e, env)?;
                        if let V::Obj(id) = v
                            && self.objects[id].list
                        {
                            v = self.object(true, self.objects[id].fields.clone())
                        }
                        fields.insert(i.to_string(), v);
                        i = i.saturating_add(1);
                    }
                }
            }
            self.allocate(fields.len() * 16)?;
            self.object(true, fields)
        };
        Ok(result)
    }
    fn eval_object(&mut self, n: &'a Ast, env: usize) -> Run<V> {
        let result = {
            let mut fields = IndexMap::new();
            for p in arr(&n["properties"]) {
                fields.insert(s(&p["key"]).into(), self.eval(&p["value"], env)?);
            }
            self.allocate(fields.len() * 16)?;
            self.object(false, fields)
        };
        Ok(result)
    }
    fn eval_call_node(&mut self, n: &'a Ast, env: usize) -> Run<V> {
        let result = {
            let callee = &n["callee"];
            if callee.kind() == "Member" {
                let (o, k) = self.target(callee, env)?;
                let obj = o.unwrap();
                if obj == V::Null && n["optional"].scalar() == true {
                    V::Null
                } else {
                    let args = self.values(&n["arguments"], env)?;
                    self.call_method(obj, &k, args)?
                }
            } else {
                let f = self.eval(callee, env)?;
                let a = self.values(&n["arguments"], env)?;
                if !matches!(f, V::Native(_) | V::Fn(_)) && callee.kind() == "Identifier" {
                    return Err(error(
                        error_code::NotCallable,
                        format!("Call global function {}", s(&callee["name"])),
                    ));
                }
                self.call(f, a, V::Null)?
            }
        };
        Ok(result)
    }
    fn eval_new(&mut self, n: &'a Ast, env: usize) -> Run<V> {
        let result = {
            let class = self.lookup(env, s(&n["callee"])).map_err(|_| {
                error(
                    error_code::UnknownName,
                    format!("Unknown class \"{}\"", s(&n["callee"])),
                )
            })?;
            let a = self.values(&n["arguments"], env)?;
            if matches!(&class,V::Native(n) if n=="Array") {
                self.builtin(class, "new", a)?
            } else {
                if !matches!(&class, V::Class(_) | V::Fn(_) | V::Native(_)) {
                    return Err(error(
                        error_code::NotCallable,
                        format!("\"{}\" is not a constructor", s(&n["callee"])),
                    ));
                }
                if let V::Fn(i) = class
                    && self.functions[i].node["arrow"].scalar() == true
                {
                    return Err(error(
                        error_code::NotCallable,
                        format!("\"{}\" is not a constructor", s(&n["callee"])),
                    ));
                }
                let v = self.object(false, IndexMap::new());
                let V::Obj(i) = v else { unreachable!() };
                self.objects[i].class = Some(class.clone());
                if let Some(f) = self.method(Some(class), "constructor")? {
                    self.call(f, a, v.clone())?;
                }
                v
            }
        };
        Ok(result)
    }
    fn eval_super(&mut self, n: &'a Ast, env: usize) -> Run<V> {
        let result = {
            let V::Class(id) = self
                .lookup(env, "#owner")
                .map_err(|_| error(error_code::RuntimeError, "'super' is not available"))?
            else {
                return Err(error(error_code::RuntimeError, "super outside method"));
            };
            let parent = self.parent(id)?;
            if parent.is_none() {
                return Err(error(
                    error_code::RuntimeError,
                    "Cannot call super without extends",
                ));
            }
            let method = n["method"].scalar().as_str().unwrap_or("constructor");
            let f = self.method(parent, method)?;
            let a = self.values(&n["arguments"], env)?;
            if method == "constructor"
                && let Some(scope) = self.binding(env, "#beforeSuper")
            {
                self.define(scope, "#beforeSuper", V::Bool(false), false)
            }
            if let Some(f) = f {
                self.call(f, a, self.lookup(env, "this")?)?
            } else if method == "constructor" {
                V::Null
            } else {
                return Err(error(
                    error_code::RuntimeError,
                    format!("Method '{method}' not found"),
                ));
            }
        };
        Ok(result)
    }
    fn eval_try(&mut self, n: &'a Ast, env: usize) -> Run<V> {
        let result = {
            let mut r = self.eval(&n["block"], env);
            if matches!(&r,Err(Signal::Error(e)) if matches!(e.code.as_str(),"StepLimit"|"TimeLimit"|"AllocLimit"))
            {
                return r;
            }
            if !n["handler"].is_null() {
                let catch = match &r {
                    Err(Signal::Throw(v)) => Some(v.clone()),
                    Err(Signal::Error(e)) => {
                        let msg = if let (Some(l), Some(c)) = (e.line, e.column) {
                            format!("[{l}:{c}] {}", e.message)
                        } else {
                            e.message.clone()
                        };
                        let v=self.import(&Value::from_json(&serde_json::json!({"code":e.code,"message":msg,"line":e.line,"column":e.column})))?;
                        if let V::Obj(id) = v {
                            self.objects[id].class = Some(V::Native("Error".into()))
                        }
                        Some(v)
                    }
                    _ => None,
                };
                if let Some(v) = catch {
                    let local = self.scope(Some(env), false);
                    self.define(local, s(&n["param"]), v, false);
                    r = self.eval(&n["handler"], local);
                    self.release(local)
                }
            }
            self.eval(&n["finalizer"], env)?;
            r?
        };
        Ok(result)
    }
    fn eval_switch(&mut self, n: &'a Ast, env: usize) -> Run<V> {
        let result = {
            let value = self.eval(&n["discriminant"], env)?;
            let cases = arr(&n["cases"]);
            let mut first = None;
            for (i, c) in cases.iter().enumerate() {
                if c["test"].is_null() {
                    first = Some(i)
                } else if self.eval(&c["test"], env)? == value {
                    first = Some(i);
                    break;
                }
            }
            for c in &cases[first.unwrap_or(cases.len())..] {
                match self.seq(&c["body"], env) {
                    Err(Signal::Break) => break,
                    r => {
                        r?;
                    }
                }
            }
            V::Null
        };
        Ok(result)
    }
    fn eval_loop(&mut self, n: &'a Ast, env: usize) -> Run<V> {
        let result = {
            let local = self.scope(Some(env), false);
            self.seq(&n["init"], local)?;
            let values = if n.kind() == "ForOf" {
                let v = self.eval(&n["iterable"], local)?;
                Some(match v {
                    V::Obj(id) => self.objects[id]
                        .fields
                        .values()
                        .cloned()
                        .collect::<Vec<_>>(),
                    V::Str(x) => x.chars().map(|c| V::Str(c.to_string())).collect(),
                    _ => return Err(error(error_code::TypeMismatch, "Expected iterable")),
                })
            } else {
                None
            };
            let mut i = 0;
            loop {
                self.tick()?;
                if let Some(a) = &values {
                    let Some(v) = a.get(i) else { break };
                    self.define(local, s(&n["name"]), v.clone(), false);
                    i += 1
                } else if !n["test"].is_null()
                    && !self.eval(&n["test"], local)?.boolean("loop condition")?
                {
                    break;
                }
                match self.eval(&n["body"], local) {
                    Ok(_) | Err(Signal::Continue) => {}
                    Err(Signal::Break) => break,
                    Err(e) => return Err(e),
                }
                self.seq(&n["update"], local)?;
            }
            V::Null
        };
        Ok(result)
    }
    fn binary(&mut self, op: &str, a: V, b: V) -> Run<V> {
        Ok(match op {
            "==" => V::Bool(a == b),
            "!=" => V::Bool(a != b),
            "instanceof" => {
                if !matches!(b, V::Class(_) | V::Fn(_) | V::Native(_)) {
                    return Err(error(
                        error_code::RuntimeError,
                        format!(
                            "Right operand of instanceof must be a class, got {}",
                            b.typename()
                        ),
                    ));
                }
                let mut p = if let V::Obj(i) = a {
                    self.objects[i].class.clone()
                } else {
                    None
                };
                let mut found = false;
                for _ in 0..100 {
                    if p.as_ref() == Some(&b) {
                        found = true;
                        break;
                    }
                    if let Some(V::Class(i)) = p {
                        p = self.parent(i)?
                    } else {
                        break;
                    }
                }
                V::Bool(found)
            }
            "+" if matches!((&a, &b), (V::Str(_), V::Str(_))) => {
                let (V::Str(mut x), V::Str(y)) = (a, b) else {
                    unreachable!()
                };
                self.allocate(x.len() + y.len())?;
                x.push_str(&y);
                V::Str(x)
            }
            _ => {
                let (x, y) = match (&a, &b) {
                    (V::Date(x), V::Date(y)) if matches!(op, "<" | ">" | "<=" | ">=") => {
                        (*x as f64, *y as f64)
                    }
                    (V::Num(x), V::Num(y)) => (*x, *y),
                    _ => {
                        return Err(error(
                            error_code::TypeMismatch,
                            format!(
                                "Operator {op} is not defined for {} and {}",
                                a.type_name(),
                                b.type_name()
                            ),
                        ));
                    }
                };
                match op {
                    "+" => V::Num(x + y),
                    "-" => V::Num(x - y),
                    "*" => V::Num(x * y),
                    "/" => V::Num(x / y),
                    "%" => V::Num(x % y),
                    "<" => V::Bool(x < y),
                    ">" => V::Bool(x > y),
                    "<=" => V::Bool(x <= y),
                    ">=" => V::Bool(x >= y),
                    "&" => V::Num((int64(x) & int64(y)) as f64),
                    "|" => V::Num((int64(x) | int64(y)) as f64),
                    "^" => V::Num((int64(x) ^ int64(y)) as f64),
                    "<<" => V::Num(int64(x).wrapping_shl(int64(y) as u32 & 31) as f64),
                    ">>" => V::Num(int64(x).wrapping_shr(int64(y) as u32 & 31) as f64),
                    ">>>" => V::Num(((int64(x) as u32).wrapping_shr(int64(y) as u32 & 31)) as f64),
                    _ => return Err(error(error_code::RuntimeError, "Unknown operator")),
                }
            }
        })
    }
}
pub(crate) fn number_string(n: f64) -> String {
    if n == 0.0 {
        "0".into()
    } else if n.is_infinite() {
        if n.is_sign_negative() {
            "-Infinity"
        } else {
            "Infinity"
        }
        .into()
    } else if n.is_nan() {
        "NaN".into()
    } else if !(1e-6..1e21).contains(&n.abs()) {
        let str = format!("{n:e}");
        if str.contains("e-") {
            str
        } else {
            str.replace('e', "e+")
        }
    } else {
        n.to_string()
    }
}

pub fn parse_timezone(s: &str) -> Result<i64> {
    let t = s.trim();
    if t.is_empty() || t.eq_ignore_ascii_case("UTC") || t.eq_ignore_ascii_case("Z") {
        return Ok(0);
    }
    if t.starts_with(['+', '-']) {
        let sign = if t.starts_with('-') { -1 } else { 1 };
        let digits = t[1..].replace(':', "");
        if digits.bytes().all(|c| c.is_ascii_digit())
            && let Ok(n) = digits.parse::<i64>()
        {
            match digits.len() {
                1 | 2 => return Ok(sign * n * 60),
                3 | 4 => return Ok(sign * ((n / 100) * 60 + n % 100)),
                _ => {}
            }
        }
    }
    t.parse::<i64>().map_err(|_| {
        MslangError::new(
            error_code::RuntimeError,
            format!("Invalid timezone: \"{t}\""),
        )
    })
}
fn int64(n: f64) -> i64 {
    if !n.is_finite() {
        return 0;
    }
    let value = n.trunc() % 18446744073709551616.0;
    if value >= 0. {
        value as u64 as i64
    } else {
        (0u64.wrapping_sub((-value) as u64)) as i64
    }
}
