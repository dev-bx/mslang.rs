use crate::constants::error_code;
use crate::runtime::{Object, Run, V, Value, Vm, error};
use base64::Engine;
use chrono::{DateTime, NaiveDate};
use indexmap::IndexMap;
use md5::{Digest, Md5};
impl Vm<'_> {
    pub(crate) fn builtin(&mut self, receiver: V, key: &str, args: Vec<V>) -> Run<V> {
        let result = self.dispatch_builtin(receiver, key, args)?;
        if let V::Str(text) = &result {
            self.allocate(text.len())?;
        }
        Ok(result)
    }
    fn dispatch_builtin(&mut self, receiver: V, key: &str, args: Vec<V>) -> Run<V> {
        let a = args.first().cloned().unwrap_or(V::Null);
        let b = args.get(1).cloned().unwrap_or(V::Null);
        let text = self.string(&a);
        let k = key.to_ascii_lowercase();
        let fallback = || error(error_code::UnknownName, format!("Unknown method {key}"));
        if k == "tostring" {
            return Ok(V::Str(self.string(&receiver)));
        }
        match receiver {
            V::Native(ref name) => match (name.as_str(), k.as_str()) {
                ("Array", "isarray") => Ok(V::Bool(matches!(a,V::Obj(i) if self.objects[i].list))),
                ("Array", "new") => {
                    if args.len() != 1 {
                        return self.list(args);
                    }
                    let count = to_number(&a);
                    if count < 0. || count.fract() != 0. {
                        return Err(error(error_code::RuntimeError, "Invalid array length"));
                    }
                    let n = count as usize;
                    self.allocate(n.saturating_mul(16))?;
                    Ok(self.object(true, (0..n).map(|i| (i.to_string(), V::Null)).collect()))
                }
                ("Array", "from") => match a {
                    V::Obj(i) => self.list(self.objects[i].fields.values().cloned().collect()),
                    V::Str(x) => self.list(x.chars().map(|c| V::Str(c.to_string())).collect()),
                    _ => self.list(vec![]),
                },
                ("JSON", "parse") => match serde_json::from_str(&text) {
                    Ok(v) => self.import_result(&Value::from_json(&v)),
                    Err(_) if args.len() > 1 => Ok(b),
                    Err(_) => Ok(V::Null),
                },
                ("JSON", "stringify") => {
                    let result = if args.is_empty() {
                        None
                    } else {
                        json_string(&self.export(&a)?)
                    };
                    Ok(result.map(V::Str).unwrap_or(V::Null))
                }
                ("Base64", "encode") => Ok(V::Str(
                    base64::engine::general_purpose::STANDARD.encode(text),
                )),
                ("Base64", "decode") => {
                    let mut data: Vec<_> = text
                        .bytes()
                        .filter(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'))
                        .collect();
                    if data.len() % 4 == 1 {
                        data.pop();
                    }
                    let config = base64::engine::general_purpose::NO_PAD
                        .with_decode_allow_trailing_bits(true);
                    let engine =
                        base64::engine::GeneralPurpose::new(&base64::alphabet::STANDARD, config);
                    let bytes = engine
                        .decode(data)
                        .map_err(|e| error(error_code::RuntimeError, e.to_string()))?;
                    Ok(V::Str(String::from_utf8_lossy(&bytes).into_owned()))
                }
                ("Url", "encode") => Ok(V::Str(
                    text.bytes()
                        .map(|c| {
                            if c.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&c) {
                                (c as char).to_string()
                            } else {
                                format!("%{c:02X}")
                            }
                        })
                        .collect(),
                )),
                ("String", "fromcharcode") => Ok(V::Str(
                    args.iter()
                        .filter_map(|v| {
                            u32::try_from(to_number(v) as i64)
                                .ok()
                                .and_then(char::from_u32)
                        })
                        .collect(),
                )),
                ("Url", "decode") => Ok(V::Str(
                    percent_encoding::percent_decode_str(&text)
                        .decode_utf8_lossy()
                        .into_owned(),
                )),
                ("Hash", "sha1") => Ok(V::Str(
                    sha1::Sha1::digest(text.as_bytes())
                        .iter()
                        .map(|b| format!("{b:02x}"))
                        .collect(),
                )),
                ("Hash", "md5") => Ok(V::Str(
                    Md5::digest(text.as_bytes())
                        .iter()
                        .map(|b| format!("{b:02x}"))
                        .collect(),
                )),
                ("Hash", "crc32") => Ok(V::Num(crc32fast::hash(text.as_bytes()) as f64)),
                ("DateTime", "fromtimestamp") => Ok(V::Date(a.numeric()? as i64)),
                ("DateTime", "parse") => {
                    let format = if let V::Str(pattern) = &b {
                        pattern
                    } else {
                        "YYYY-MM-DD HH:mm:ss"
                    };
                    Ok(V::Date(
                        parse_date(&text, format)?.saturating_sub(self.offset()),
                    ))
                }
                ("Math", op) => {
                    let required = match op {
                        "pow" | "atan2" | "hypot" => 2,
                        "random" | "min" | "max" => 0,
                        _ => 1,
                    };
                    if args.len() < required {
                        return Err(error(
                            error_code::RuntimeError,
                            format!("Missing argument for Math.{op}"),
                        ));
                    }
                    let x = if matches!(a, V::Obj(_)) {
                        to_number(&V::Str(text))
                    } else {
                        to_number(&a)
                    };
                    let y = to_number(&b);
                    Ok(V::Num(match op {
                        "random" => {
                            self.random_state = self
                                .random_state
                                .wrapping_mul(1664525)
                                .wrapping_add(1013904223);
                            self.random_state as f64 / 4294967296.0
                        }
                        "acosh" => libm::acosh(x),
                        "asinh" => x.asinh(),
                        "atanh" => x.atanh(),
                        "cosh" => x.cosh(),
                        "sinh" => x.sinh(),
                        "tanh" => x.tanh(),
                        "expm1" => x.exp_m1(),
                        "hypot" => x.hypot(y),
                        "log1p" => x.ln_1p(),
                        "abs" => x.abs(),
                        "floor" => x.floor(),
                        "ceil" => x.ceil(),
                        "round" => (x + 0.5).floor(),
                        "trunc" => x.trunc(),
                        "sqrt" => x.sqrt(),
                        "sin" => x.sin(),
                        "cos" => x.cos(),
                        "tan" => x.tan(),
                        "asin" => x.asin(),
                        "acos" => x.acos(),
                        "atan" => x.atan(),
                        "atan2" => x.atan2(y),
                        "pow" => x.powf(y),
                        "exp" => x.exp(),
                        "log" => x.ln(),
                        "log10" => x.log10(),
                        "sign" if x == 0. => x,
                        "sign" => x.signum(),
                        "min" => args.iter().map(to_number).fold(f64::INFINITY, f64::min),
                        "max" => args.iter().map(to_number).fold(f64::NEG_INFINITY, f64::max),
                        _ => return Err(fallback()),
                    }))
                }
                ("Number", "isfinite") => Ok(V::Bool(matches!(a,V::Num(n)if n.is_finite()))),
                ("Number", "isnan") => Ok(V::Bool(matches!(a,V::Num(n)if n.is_nan()))),
                ("Number", "isinteger") => Ok(V::Bool(matches!(a,V::Num(n)if n.fract()==0.))),
                ("Number", "parseint") => Ok(V::Num(parse_int(&text, to_number(&b)))),
                ("Number", "parsefloat") => Ok(V::Num(parse_float(&text))),
                ("Number", "roundto" | "format") => {
                    let x = args.first().map_or(f64::NAN, to_number);
                    let precision = to_number(&b);
                    let p = if precision.is_finite() {
                        precision.clamp(0., 100.) as usize
                    } else {
                        0
                    };
                    let fixed = fixed_decimal(x, p);
                    if k == "roundto" {
                        return Ok(V::Num(if x.is_finite() {
                            fixed.parse().unwrap_or(x)
                        } else {
                            x
                        }));
                    }
                    if !x.is_finite() {
                        return Ok(V::Str(fixed));
                    }
                    let st = if fixed.bytes().all(|c| matches!(c, b'0' | b'-' | b'.')) {
                        fixed.trim_start_matches('-')
                    } else {
                        &fixed
                    };
                    let (int, frac) = st.split_once('.').unwrap_or((st, ""));
                    let mut out = String::new();
                    for (i, c) in int.chars().enumerate() {
                        if i > 0
                            && (int.len() - i).is_multiple_of(3)
                            && c != '-'
                            && !out.ends_with('-')
                        {
                            out.push_str(
                                &args
                                    .get(3)
                                    .map(|v| self.string(v))
                                    .unwrap_or_else(|| ",".into()),
                            )
                        }
                        out.push(c)
                    }
                    if p > 0 {
                        out.push_str(
                            &args
                                .get(2)
                                .map(|v| self.string(v))
                                .unwrap_or_else(|| ".".into()),
                        );
                        out.push_str(frac)
                    }
                    Ok(V::Str(out))
                }
                ("Object", m) => self.object_builtin(m, &args),
                _ => Err(fallback()),
            },
            V::Str(st) => {
                let chars: Vec<_> = st.chars().collect();
                let n = chars.len();
                Ok(match k.as_str() {
                    "length" => V::Num(n as f64),
                    "concat" => {
                        V::Str(st + &args.iter().map(|v| self.string(v)).collect::<String>())
                    }
                    "charat" | "charcodeat" => {
                        let c = chars.get(to_number(&a) as i64 as usize);
                        if k == "charat" {
                            V::Str(c.map(char::to_string).unwrap_or_default())
                        } else {
                            V::Num(c.map(|c| *c as u32 as f64).unwrap_or(f64::NAN))
                        }
                    }
                    "toupper" | "touppercase" => V::Str(st.to_uppercase()),
                    "tolower" | "tolowercase" => V::Str(st.to_lowercase()),
                    "trim" => V::Str(st.trim().into()),
                    "trimstart" => V::Str(st.trim_start().into()),
                    "trimend" => V::Str(st.trim_end().into()),
                    "contains" | "includes" => V::Bool(st.contains(&text)),
                    "startswith" => V::Bool(st.starts_with(&text)),
                    "endswith" => V::Bool(st.ends_with(&text)),
                    "indexof" | "lastindexof" => V::Num(
                        (if k == "indexof" {
                            let byte = st
                                .char_indices()
                                .nth(index(&b, n, 0))
                                .map_or(st.len(), |(i, _)| i);
                            st[byte..].find(&text).map(|i| i + byte)
                        } else {
                            st.rfind(&text)
                        })
                        .map(|i| st[..i].chars().count() as f64)
                        .unwrap_or(-1.),
                    ),
                    "slice" | "substr" | "substring" => {
                        let from = index(&a, n, 0);
                        let end = if k != "slice" {
                            from.saturating_add(index(&b, n, n)).min(n)
                        } else {
                            index(&b, n, n)
                        };
                        V::Str(chars[from..end.max(from)].iter().collect())
                    }
                    "split" => {
                        let limit = if b == V::Null {
                            usize::MAX
                        } else {
                            to_number(&b) as usize
                        };
                        let vals = if args.is_empty() {
                            vec![V::Str(st)]
                        } else if text.is_empty() {
                            chars
                                .into_iter()
                                .take(limit)
                                .map(|c| V::Str(c.into()))
                                .collect()
                        } else {
                            st.split(&text)
                                .take(limit)
                                .map(|s| V::Str(s.into()))
                                .collect()
                        };
                        self.list(vals)?
                    }
                    "replace" => V::Str(st.replacen(&text, &self.string(&b), 1)),
                    "replaceall" => V::Str(st.replace(&text, &self.string(&b))),
                    "repeat" => {
                        if to_number(&a) < 0. {
                            return Err(error(error_code::RuntimeError, "Invalid count value"));
                        }
                        let count = to_number(&a) as usize;
                        let len = st
                            .len()
                            .checked_mul(count)
                            .ok_or_else(|| error(error_code::AllocLimit, "String too large"))?;
                        self.check_allocation(len)?;
                        V::Str(st.repeat(count))
                    }
                    "padstart" | "padend" => {
                        let target = to_number(&a) as usize;
                        let fill = if b == V::Null {
                            " ".into()
                        } else {
                            self.string(&b)
                        };
                        let len = target.saturating_sub(n);
                        if fill.is_empty() || len == 0 {
                            return Ok(V::Str(st));
                        }
                        let chars = fill.chars().count();
                        let bytes = (len / chars).saturating_mul(fill.len()).saturating_add(
                            fill.chars().take(len % chars).map(char::len_utf8).sum(),
                        );
                        self.check_allocation(st.len().saturating_add(bytes))?;
                        let pad: String = fill.chars().cycle().take(len).collect();
                        V::Str(if k == "padstart" {
                            pad + &st
                        } else {
                            st + &pad
                        })
                    }
                    _ => return Err(fallback()),
                })
            }
            V::Num(n) if k == "tofixed" => {
                let p = to_number(&a) as i64;
                if !(0..=100).contains(&p) {
                    return Err(error(
                        error_code::RuntimeError,
                        "toFixed() digits argument must be between 0 and 100",
                    ));
                }
                Ok(V::Str(fixed_decimal(n, p as usize)))
            }
            V::Date(t)
                if matches!(
                    k.as_str(),
                    "addseconds" | "addminutes" | "addhours" | "adddays"
                ) =>
            {
                let unit = match k.as_str() {
                    "addseconds" => 1,
                    "addminutes" => 60,
                    "addhours" => 3600,
                    _ => 86400,
                };
                Ok(V::Date(t.saturating_add(
                    (a.numeric()? as i64).saturating_mul(unit),
                )))
            }
            V::Date(t) if k == "format" => Ok(V::Str(
                DateTime::from_timestamp(t.saturating_add(self.offset()), 0)
                    .ok_or_else(|| error(error_code::RuntimeError, "Invalid date"))?
                    .format(&date_format(if args.is_empty() {
                        "YYYY-MM-DD HH:mm:ss"
                    } else {
                        &text
                    }))
                    .to_string(),
            )),
            V::Obj(id) if self.objects[id].list => self.array_builtin(id, &k, args),
            _ => Err(fallback()),
        }
    }
    fn object_builtin(&mut self, k: &str, args: &[V]) -> Run<V> {
        let a = args.first().cloned().unwrap_or(V::Null);
        let fields = if let V::Obj(id) = a {
            self.objects[id].fields.clone()
        } else if let V::Str(t) = &a {
            t.chars()
                .enumerate()
                .map(|(i, c)| (i.to_string(), V::Str(c.to_string())))
                .collect()
        } else {
            IndexMap::new()
        };
        match k {
            "keys" | "values" | "entries" => {
                let mut items: Vec<_> = fields.into_iter().collect();
                items.sort_by_key(|(k, _)| k.parse::<u32>().unwrap_or(u32::MAX));
                let mut out = vec![];
                for (k1, v) in items {
                    let key = V::Str(k1);
                    out.push(match k {
                        "keys" => key,
                        "values" => v,
                        _ => self.list(vec![key, v])?,
                    })
                }
                self.list(out)
            }
            "removekey" => {
                let mut fields = fields;
                fields.shift_remove(&self.string(args.get(1).unwrap_or(&V::Null)));
                Ok(self.object(false, fields))
            }
            "isempty" => Ok(V::Bool(
                fields.is_empty() && matches!(a, V::Obj(_) | V::Str(_) | V::Null),
            )),
            "get" | "has" => {
                let mut v = a;
                for key in self.string(args.get(1).unwrap_or(&V::Null)).split('.') {
                    v = self.get(&v, key);
                }
                Ok(if k == "has" {
                    V::Bool(v != V::Null)
                } else if v == V::Null {
                    args.get(2).cloned().unwrap_or(V::Null)
                } else {
                    v
                })
            }
            "merge" | "assign" => {
                if self.stack.exhausted() {
                    return Err(error(
                        error_code::RuntimeError,
                        "Maximum object depth exceeded",
                    ));
                }
                let mut out = fields;
                for v in args.iter().skip(1) {
                    if let V::Obj(i) = v {
                        for (key, v) in self.objects[*i].fields.clone() {
                            let item = if k == "merge"
                                && matches!(out.get(&key),Some(V::Obj(j)) if !self.objects[*j].list)
                                && matches!(v,V::Obj(j)if !self.objects[j].list)
                            {
                                self.object_builtin("merge", &[out[&key].clone(), v])?
                            } else {
                                v
                            };
                            out.insert(key, item);
                        }
                    }
                }
                if k == "assign"
                    && let V::Obj(i) = a
                {
                    self.objects[i].set_fields(out);
                    return Ok(a);
                }
                Ok(self.object(false, out))
            }
            "pick" | "omit" => {
                let keys = match args.get(1) {
                    Some(V::Obj(i)) => self.objects[*i]
                        .fields
                        .values()
                        .map(|v| self.string(v))
                        .collect(),
                    _ => Vec::new(),
                };
                Ok(self.object(
                    false,
                    fields
                        .into_iter()
                        .filter(|(key, _)| keys.contains(key) == (k == "pick"))
                        .collect(),
                ))
            }
            "fromentries" => {
                let mut out = IndexMap::new();
                for e in fields.values() {
                    let k = self.string(&self.get(e, "0"));
                    out.insert(k, self.get(e, "1"));
                }
                Ok(self.object(false, out))
            }
            _ => Err(error(
                error_code::UnknownName,
                format!("Unknown Object method {k}"),
            )),
        }
    }
    fn array_builtin(&mut self, id: usize, k: &str, args: Vec<V>) -> Run<V> {
        let a = args.first().cloned().unwrap_or(V::Null);
        let b = args.get(1).cloned().unwrap_or(V::Null);
        let n = self.objects[id].fields.len();
        if k == "push" {
            self.allocate(args.len() * 16)?;
            for v in args {
                self.objects[id].push(v);
            }
            return Ok(V::Num(self.objects[id].fields.len() as f64));
        }
        if k == "pop" {
            return Ok(self.objects[id].pop());
        }
        let vals: Vec<V> = self.objects[id].fields.values().cloned().collect();
        let mut out = vec![];
        match k {
            "count" => Ok(V::Num(n as f64)),
            "unique" => {
                for v in vals {
                    if !out.contains(&v) {
                        out.push(v)
                    }
                }
                self.list(out)
            }
            "fill" => {
                let start = index(&b, n, 0);
                let end = index(args.get(2).unwrap_or(&V::Null), n, n);
                for i in start..end {
                    self.objects[id].insert(i.to_string(), a.clone());
                }
                Ok(V::Obj(id))
            }
            "shift" | "unshift" => {
                let object = &mut self.objects[id];
                let mut fields = std::mem::take(&mut object.fields);
                let value = if k == "shift" {
                    let first = fields
                        .shift_remove_index(0)
                        .map(|(_, v)| v)
                        .unwrap_or(V::Null);
                    object.set_fields(Object::reindex(fields));
                    first
                } else {
                    let prefix = args.into_iter().map(|v| ("0".into(), v));
                    object.set_fields(Object::reindex(prefix.chain(fields)));
                    V::Num(object.fields.len() as f64)
                };
                Ok(value)
            }
            "keys" => self.list(
                self.objects[id]
                    .fields
                    .keys()
                    .map(|k| {
                        k.parse::<i64>()
                            .ok()
                            .filter(|n| n.to_string() == *k)
                            .map(|n| V::Num(n as f64))
                            .unwrap_or_else(|| V::Str(k.clone()))
                    })
                    .collect(),
            ),
            "values" => self.list(vals),
            "join" => Ok(V::Str(
                vals.iter()
                    .map(|v| {
                        if *v == V::Null {
                            String::new()
                        } else {
                            self.string(v)
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(&if args.is_empty() {
                        ",".into()
                    } else {
                        self.string(&a)
                    }),
            )),
            "slice" => {
                let from = index(&a, n, 0);
                let end = index(&b, n, n);
                self.list(vals[from..end.max(from)].to_vec())
            }
            "includes" | "contains" => Ok(V::Bool(vals.contains(&a))),
            "indexof" => Ok(V::Num(
                self.objects[id]
                    .fields
                    .iter()
                    .find(|(_, v)| **v == a)
                    .map(|(key, _)| {
                        key.chars()
                            .take_while(|c| c.is_ascii_digit())
                            .collect::<String>()
                            .parse()
                            .unwrap_or(0.)
                    })
                    .unwrap_or(-1.),
            )),
            "concat" => {
                let mut result = Object::default();
                result.set_fields(self.objects[id].fields.clone());
                for v in args {
                    if let V::Obj(other) = v
                        && self.objects[other].list
                    {
                        let original = std::mem::take(&mut result.fields);
                        result.set_fields(Object::reindex(
                            original
                                .into_iter()
                                .chain(self.objects[other].fields.clone()),
                        ));
                    } else {
                        result.push(v);
                    }
                }
                self.allocate(result.fields.len().saturating_mul(16))?;
                Ok(self.object(true, result.fields))
            }
            "reverse" => {
                self.allocate(n.saturating_mul(16))?;
                let fields = Object::reindex(self.objects[id].fields.clone().into_iter().rev());
                Ok(self.object(true, fields))
            }
            "flip" => {
                self.allocate(n * 16)?;
                let pairs = self.objects[id]
                    .fields
                    .iter()
                    .map(|(k, v)| {
                        (
                            self.string(v),
                            k.parse::<i64>()
                                .ok()
                                .filter(|n| n.to_string() == *k)
                                .map(|n| V::Num(n as f64))
                                .unwrap_or_else(|| V::Str(k.clone())),
                        )
                    })
                    .collect();
                Ok(self.object(true, pairs))
            }
            "flat" => {
                let mut stack: Vec<_> = vals
                    .into_iter()
                    .rev()
                    .map(|v| {
                        (
                            v,
                            if a == V::Null {
                                1
                            } else {
                                to_number(&a) as usize
                            },
                        )
                    })
                    .collect();
                while let Some((v, d)) = stack.pop() {
                    self.tick()?;
                    if let V::Obj(i) = v
                        && self.objects[i].list
                        && d > 0
                    {
                        stack.extend(
                            self.objects[i]
                                .fields
                                .values()
                                .rev()
                                .cloned()
                                .map(|v| (v, d - 1)),
                        )
                    } else {
                        out.push(v)
                    }
                }
                self.list(out)
            }
            "splice" | "sort" => {
                let mut vals = vals;
                if k == "splice" {
                    let start = index(&a, n, 0);
                    let count = if args.len() < 2 {
                        n - start
                    } else {
                        to_number(&b) as usize
                    };
                    out = vals
                        .splice(
                            start..start.saturating_add(count).min(n),
                            args.into_iter().skip(2),
                        )
                        .collect()
                } else if a == V::Null {
                    vals.sort_by_cached_key(|v| self.string(v))
                } else {
                    let mut width = 1;
                    while width < n {
                        let mut sorted = Vec::with_capacity(n);
                        for start in (0..n).step_by(width * 2) {
                            let mid = (start + width).min(n);
                            let end = (mid + width).min(n);
                            let (mut i, mut j) = (start, mid);
                            while i < mid && j < end {
                                let cmp = self
                                    .call(
                                        a.clone(),
                                        vec![vals[i].clone(), vals[j].clone()],
                                        V::Null,
                                    )?
                                    .numeric()?;
                                if cmp <= 0. {
                                    sorted.push(vals[i].clone());
                                    i += 1
                                } else {
                                    sorted.push(vals[j].clone());
                                    j += 1
                                }
                            }
                            sorted.extend_from_slice(&vals[i..mid]);
                            sorted.extend_from_slice(&vals[j..end])
                        }
                        vals = sorted;
                        width *= 2
                    }
                }
                self.objects[id].set_fields(
                    vals.into_iter()
                        .enumerate()
                        .map(|(i, v)| (i.to_string(), v))
                        .collect(),
                );
                if k == "sort" {
                    Ok(V::Obj(id))
                } else {
                    self.list(out)
                }
            }
            "map" | "filter" | "some" | "every" | "find" | "findindex" | "reduce" | "foreach" => {
                if !matches!(a, V::Fn(_) | V::Native(_)) {
                    return Err(error(
                        error_code::RuntimeError,
                        "callback is not a function",
                    ));
                }
                if k == "reduce" && n == 0 && args.len() < 2 {
                    return Err(error(error_code::RuntimeError, "Reduce of empty array"));
                }
                let mut acc = b;
                for (i, v) in vals.into_iter().enumerate() {
                    let mut params = vec![v.clone(), V::Num(i as f64), V::Obj(id)];
                    if k == "reduce" {
                        if i == 0 && args.len() < 2 {
                            acc = v;
                            continue;
                        }
                        params.insert(0, acc.clone())
                    }
                    let r = self.call(a.clone(), params, V::Null)?;
                    match k {
                        "map" => out.push(r),
                        "foreach" => {}
                        "reduce" => acc = r,
                        _ => {
                            let yes = r.boolean(&format!("{k} callback"))?;
                            match (k, yes) {
                                ("filter", true) => out.push(v),
                                ("some", true) | ("every", false) => return Ok(V::Bool(yes)),
                                ("find", true) => return Ok(v),
                                ("findindex", true) => return Ok(V::Num(i as f64)),
                                _ => {}
                            }
                        }
                    }
                }
                match k {
                    "map" | "filter" => self.list(out),
                    "reduce" => Ok(acc),
                    "some" | "every" => Ok(V::Bool(k == "every")),
                    "findindex" => Ok(V::Num(-1.)),
                    _ => Ok(V::Null),
                }
            }
            _ => Err(error(
                error_code::UnknownName,
                format!("Unknown array method {k}"),
            )),
        }
    }
}
fn json_string(value: &Value) -> Option<String> {
    Some(match value {
        Value::Void | Value::Undefined => return None,
        Value::Reference(_) if value.type_id() == crate::constants::variable_type::vtFunction => {
            return None;
        }
        Value::Reference(_) | Value::Date(_) => "{}".into(),
        Value::Number(n) if !n.is_finite() => "null".into(),
        Value::Number(n) => crate::runtime::number_string(*n),
        Value::String(s) => serde_json::Value::String(s.clone()).to_string(),
        Value::Array(values) => {
            let items = values
                .iter()
                .map(|v| json_string(v).unwrap_or_else(|| "null".into()))
                .collect::<Vec<_>>();
            format!("[{}]", items.join(","))
        }
        Value::Map(map) | Value::Object(map) => {
            let mut fields = map.iter().collect::<Vec<_>>();
            fields.sort_by_key(|(k, _)| {
                k.parse::<u32>()
                    .ok()
                    .filter(|n| n.to_string() == **k)
                    .unwrap_or(u32::MAX)
            });
            let items = fields
                .into_iter()
                .filter_map(|(k, v)| {
                    let key = serde_json::Value::String(k.clone());
                    json_string(v).map(|v| format!("{key}:{v}"))
                })
                .collect::<Vec<_>>();
            format!("{{{}}}", items.join(","))
        }
        Value::Null => "null".into(),
        Value::Bool(v) => v.to_string(),
    })
}

fn parse_date(input: &str, pattern: &str) -> Run<i64> {
    let tokens = ["YYYY", "MM", "DD", "HH", "mm", "ss"];
    let mut parts = [1970_i64, 1, 1, 0, 0, 0];
    let mut pattern = pattern.as_bytes();
    let mut input = input.as_bytes();
    while !pattern.is_empty() {
        let token = tokens
            .iter()
            .position(|t| pattern.starts_with(t.as_bytes()));
        let len = token.map_or(1, |i| tokens[i].len());
        let available = len.min(input.len());
        if let Some(i) = token {
            let digits = input[..available].iter().take_while(|b| b.is_ascii_digit());
            parts[i] = digits.fold(0i64, |v, b| v * 10 + i64::from(*b - b'0'));
        }
        pattern = &pattern[len..];
        input = &input[available..];
    }
    let [mut year, month, day, hour, minute, second] = parts;
    year += match year {
        0..=69 => 2000,
        70..=100 => 1900,
        _ => 0,
    };
    year += (month - 1).div_euclid(12);
    let month = (month - 1).rem_euclid(12) + 1;
    let date = NaiveDate::from_ymd_opt(year as i32, month as u32, 1)
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .ok_or_else(|| error(error_code::RuntimeError, "Invalid date"))?;
    Ok(date.and_utc().timestamp() + (day - 1) * 86400 + hour * 3600 + minute * 60 + second)
}

fn parse_int(text: &str, radix: f64) -> f64 {
    let text = text.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let sign = if text.starts_with('-') { -1. } else { 1. };
    let mut digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    let mut radix = radix.trunc().rem_euclid(4294967296.) as u32;
    if matches!(radix, 0 | 16)
        && let Some(s) = digits
            .strip_prefix("0x")
            .or_else(|| digits.strip_prefix("0X"))
    {
        digits = s;
        radix = 16;
    }
    if radix == 0 {
        radix = 10;
    }
    if !(2..=36).contains(&radix) {
        return f64::NAN;
    }
    let count = digits.chars().take_while(|c| c.is_digit(radix)).count();
    if count == 0 {
        return f64::NAN;
    }
    let digits = &digits[..count];
    sign * if radix == 10 {
        digits.parse::<f64>().unwrap_or(f64::NAN)
    } else {
        digits.chars().fold(0., |n, c| {
            n * f64::from(radix) + f64::from(c.to_digit(radix).unwrap())
        })
    }
}

fn parse_float(text: &str) -> f64 {
    let text = text.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let unsigned = text.strip_prefix(['-', '+']).unwrap_or(text);
    if unsigned.starts_with("Infinity") {
        return if text.starts_with('-') {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    let integer = unsigned.bytes().take_while(u8::is_ascii_digit).count();
    let mut size = integer;
    if let Some(frac) = unsigned[integer..].strip_prefix('.') {
        size += 1 + frac.bytes().take_while(u8::is_ascii_digit).count();
    }
    if size == 0 || &unsigned[..size] == "." {
        return f64::NAN;
    }
    if let Some(exp) = unsigned[size..].strip_prefix(['e', 'E']) {
        let digits = exp.strip_prefix(['-', '+']).unwrap_or(exp);
        let count = digits.bytes().take_while(u8::is_ascii_digit).count();
        if count > 0 {
            size += 1 + exp.len() - digits.len() + count;
        }
    }
    text[..text.len() - unsigned.len() + size]
        .parse()
        .unwrap_or(f64::NAN)
}

fn fixed_decimal(x: f64, precision: usize) -> String {
    if !x.is_finite() || x.abs() >= 1e21 {
        return crate::runtime::number_string(x);
    }
    // A binary64 has at most 1074 fractional decimal digits. Round its exact
    // decimal expansion once, away from zero at a midpoint.
    let exact = format!("{:.1074}", x.abs());
    let mut digits: Vec<_> = exact.bytes().filter(|b| *b != b'.').collect();
    let kept = exact.find('.').unwrap() + precision;
    let round_up = digits[kept] >= b'5';
    digits.truncate(kept);
    if round_up {
        let mut i = digits.len();
        while i > 0 && digits[i - 1] == b'9' {
            digits[i - 1] = b'0';
            i -= 1;
        }
        if i == 0 {
            digits.insert(0, b'1');
        } else {
            digits[i - 1] += 1;
        }
    }
    if precision > 0 {
        digits.insert(digits.len() - precision, b'.');
    }
    if x < 0. {
        digits.insert(0, b'-');
    }
    String::from_utf8(digits).unwrap()
}

fn date_format(s: &str) -> String {
    s.replace('%', "%%")
        .replace("YYYY", "%Y")
        .replace("MM", "%m")
        .replace("DD", "%d")
        .replace("HH", "%H")
        .replace("mm", "%M")
        .replace("ss", "%S")
}
fn index(v: &V, len: usize, default: usize) -> usize {
    if v == &V::Null {
        return default;
    }
    let i = to_number(v) as i64;
    if i < 0 {
        len.saturating_sub(i.unsigned_abs() as usize)
    } else {
        (i as usize).min(len)
    }
}
fn to_number(v: &V) -> f64 {
    match v {
        V::Num(n) => *n,
        V::Null => 0.,
        V::Bool(b) => {
            if *b {
                1.
            } else {
                0.
            }
        }
        V::Str(s) => {
            let s = s.trim();
            if s.is_empty() {
                0.
            } else if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
                u64::from_str_radix(h, 16)
                    .map(|n| n as f64)
                    .unwrap_or(f64::NAN)
            } else {
                s.parse().unwrap_or(f64::NAN)
            }
        }
        _ => f64::NAN,
    }
}
