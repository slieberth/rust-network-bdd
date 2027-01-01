//! Deterministic, allow-listed functions and bounded typed runtime expressions.
use crate::variables::{VariableError, VariableStore};
use serde_json::{Value, json};
use std::{fmt, net::Ipv4Addr};

const MAX_DEPTH: usize = 16;
const MAX_NODES: usize = 128;
const MAX_ARGS: usize = 32;
const MAX_STRING_BYTES: usize = 65_536;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FunctionError {
    UnknownFunction,
    Arity,
    Type,
    Overflow,
    DivisionByZero,
    InvalidArgument,
    InvalidExpression,
    Limit,
    Variable(VariableError),
}

impl fmt::Display for FunctionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownFunction => f.write_str("Unknown runtime function"),
            Self::Arity => f.write_str("Wrong number of function arguments"),
            Self::Type => f.write_str("Invalid runtime function argument type"),
            Self::Overflow => f.write_str("Integer result outside supported range"),
            Self::DivisionByZero => f.write_str("Division by zero"),
            Self::InvalidArgument => f.write_str("Invalid runtime function argument"),
            Self::InvalidExpression => f.write_str("Invalid runtime expression"),
            Self::Limit => f.write_str("Runtime expression or string limit exceeded"),
            Self::Variable(error) => fmt::Display::fmt(error, f),
        }
    }
}

impl std::error::Error for FunctionError {}

impl From<VariableError> for FunctionError {
    fn from(error: VariableError) -> Self {
        Self::Variable(error)
    }
}

fn scalar(value: &Value) -> Result<(), FunctionError> {
    if value.is_array() || value.is_object() {
        return Err(FunctionError::Type);
    }
    if value.as_str().is_some_and(|s| s.len() > MAX_STRING_BYTES) {
        return Err(FunctionError::Limit);
    }
    Ok(())
}

fn arity(args: &[Value], count: usize) -> Result<(), FunctionError> {
    if args.len() == count { Ok(()) } else { Err(FunctionError::Arity) }
}

fn integer(value: &Value) -> Result<i128, FunctionError> {
    value.as_i64().map(i128::from).or_else(|| value.as_u64().map(i128::from))
        .ok_or(FunctionError::Type)
}

fn integer_result(value: i128) -> Result<Value, FunctionError> {
    if let Ok(value) = u64::try_from(value) {
        Ok(json!(value))
    } else if let Ok(value) = i64::try_from(value) {
        Ok(json!(value))
    } else {
        Err(FunctionError::Overflow)
    }
}

fn string(value: &Value) -> Result<&str, FunctionError> {
    value.as_str().ok_or(FunctionError::Type)
}

/// The dispatcher is a closed allow-list. No process, file, environment or network access.
pub struct FunctionDispatcher;

impl FunctionDispatcher {
    pub fn call(name: &str, args: &[Value]) -> Result<Value, FunctionError> {
        if args.len() > MAX_ARGS { return Err(FunctionError::Limit); }
        for arg in args { scalar(arg)?; }
        let result = match name {
            "add" | "subtract" | "multiply" | "divide" => {
                arity(args, 2)?;
                let a = integer(&args[0])?;
                let b = integer(&args[1])?;
                let result = match name {
                    "add" => a.checked_add(b),
                    "subtract" => a.checked_sub(b),
                    "multiply" => a.checked_mul(b),
                    "divide" if b == 0 => return Err(FunctionError::DivisionByZero),
                    "divide" => a.checked_div(b),
                    _ => unreachable!(),
                }.ok_or(FunctionError::Overflow)?;
                integer_result(result)?
            }
            "concat" => {
                if args.is_empty() { return Err(FunctionError::Arity); }
                let mut out = String::new();
                for arg in args {
                    let text = string(arg)?;
                    if out.len() + text.len() > MAX_STRING_BYTES { return Err(FunctionError::Limit); }
                    out.push_str(text);
                }
                Value::String(out)
            }
            "trim" | "upper" | "lower" => {
                arity(args, 1)?;
                let text = string(&args[0])?;
                Value::String(match name {
                    "trim" => text.trim().to_owned(),
                    "upper" => text.to_uppercase(),
                    "lower" => text.to_lowercase(),
                    _ => unreachable!(),
                })
            }
            "to_integer" => {
                arity(args, 1)?;
                let text = string(&args[0])?;
                let parsed = text.parse::<i128>().map_err(|_| FunctionError::InvalidArgument)?;
                integer_result(parsed)?
            }
            "equals" => {
                arity(args, 2)?;
                Value::Bool(args[0] == args[1])
            }
            "loss_basis_points_ceil" => {
                arity(args, 2)?;
                let tx = args[0].as_u64().ok_or(FunctionError::Type)?;
                let rx = args[1].as_u64().ok_or(FunctionError::Type)?;
                if tx == 0 || rx > tx { return Err(FunctionError::InvalidArgument); }
                let numerator = u128::from(tx - rx) * 10_000;
                let denominator = u128::from(tx);
                json!(u64::try_from(numerator.div_ceil(denominator)).map_err(|_| FunctionError::Overflow)?)
            }
            "ipv4_in_subnet" => {
                arity(args, 2)?;
                let address = string(&args[0])?.parse::<Ipv4Addr>().map_err(|_| FunctionError::InvalidArgument)?;
                let (network, prefix) = string(&args[1])?.split_once('/').ok_or(FunctionError::InvalidArgument)?;
                let network = network.parse::<Ipv4Addr>().map_err(|_| FunctionError::InvalidArgument)?;
                let prefix = prefix.parse::<u32>().map_err(|_| FunctionError::InvalidArgument)?;
                if prefix > 32 { return Err(FunctionError::InvalidArgument); }
                let mask = if prefix == 0 { 0 } else { u32::MAX << (32 - prefix) };
                Value::Bool((u32::from(address) & mask) == (u32::from(network) & mask))
            }
            _ => return Err(FunctionError::UnknownFunction),
        };
        scalar(&result)?;
        Ok(result)
    }

    /// Scalars are literal; {"var":"name"} preserves type;
    /// {"call":"name","args":[...]} recursively evaluates arguments.
    pub fn evaluate(store: &VariableStore, expression: &Value) -> Result<Value, FunctionError> {
        let mut nodes = 0;
        Self::eval(store, expression, 0, &mut nodes)
    }

    fn eval(store: &VariableStore, expression: &Value, depth: usize, nodes: &mut usize)
        -> Result<Value, FunctionError>
    {
        *nodes += 1;
        if depth > MAX_DEPTH || *nodes > MAX_NODES { return Err(FunctionError::Limit); }
        if let Some(object) = expression.as_object() {
            if object.len() == 1 {
                if let Some(name) = object.get("var").and_then(Value::as_str) {
                    let value = store.get(name)?;
                    scalar(value)?;
                    return Ok(value.clone());
                }
            }
            if object.len() == 2 {
                if let (Some(name), Some(args)) = (object.get("call").and_then(Value::as_str),
                    object.get("args").and_then(Value::as_array))
                {
                    if args.len() > MAX_ARGS { return Err(FunctionError::Limit); }
                    let values = args.iter().map(|arg| Self::eval(store, arg, depth + 1, nodes))
                        .collect::<Result<Vec<_>, _>>()?;
                    return Self::call(name, &values);
                }
            }
            return Err(FunctionError::InvalidExpression);
        }
        if expression.is_array() { return Err(FunctionError::InvalidExpression); }
        scalar(expression)?;
        Ok(expression.clone())
    }

    /// Evaluate completely before replacing the destination. Errors leave the store unchanged.
    pub fn evaluate_into(store: &mut VariableStore, destination: &str, expression: &Value)
        -> Result<(), FunctionError>
    {
        let value = Self::evaluate(store, expression)?;
        store.set(destination, value)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use FunctionError::*;

    #[test]
    fn exact_arithmetic_and_signed_results() {
        assert_eq!(FunctionDispatcher::call("add", &[json!(u64::MAX - 1), json!(1)]).unwrap(), json!(u64::MAX));
        assert_eq!(FunctionDispatcher::call("subtract", &[json!(1), json!(5)]).unwrap(), json!(-4));
        assert_eq!(FunctionDispatcher::call("multiply", &[json!(-3), json!(4)]).unwrap(), json!(-12));
        assert_eq!(FunctionDispatcher::call("divide", &[json!(-7), json!(2)]).unwrap(), json!(-3));
    }

    #[test]
    fn arithmetic_failures_are_explicit() {
        assert_eq!(FunctionDispatcher::call("add", &[json!(u64::MAX), json!(1)]), Err(Overflow));
        assert_eq!(FunctionDispatcher::call("subtract", &[json!(i64::MIN), json!(1)]), Err(Overflow));
        assert_eq!(FunctionDispatcher::call("multiply", &[json!(u64::MAX), json!(u64::MAX)]), Err(Overflow));
        assert_eq!(FunctionDispatcher::call("divide", &[json!(1), json!(0)]), Err(DivisionByZero));
        assert_eq!(FunctionDispatcher::call("add", &[json!(1.5), json!(2)]), Err(Type));
        assert_eq!(FunctionDispatcher::call("add", &[json!("1"), json!(2)]), Err(Type));
    }

    #[test]
    fn string_transforms_and_explicit_integer_conversion() {
        assert_eq!(FunctionDispatcher::call("trim", &[json!("  established  ")]).unwrap(), json!("established"));
        assert_eq!(FunctionDispatcher::call("upper", &[json!("äst")]).unwrap(), json!("ÄST"));
        assert_eq!(FunctionDispatcher::call("lower", &[json!("UP")]).unwrap(), json!("up"));
        assert_eq!(FunctionDispatcher::call("concat", &[json!("peer-"), json!("1")]).unwrap(), json!("peer-1"));
        assert_eq!(FunctionDispatcher::call("to_integer", &[json!("18446744073709551615")]).unwrap(), json!(u64::MAX));
        assert_eq!(FunctionDispatcher::call("to_integer", &[json!("2.5")]), Err(InvalidArgument));
        assert_eq!(FunctionDispatcher::call("equals", &[json!(1), json!("1")]).unwrap(), json!(false));
    }

    #[test]
    fn loss_uses_exact_conservative_integer_basis_points() {
        for (tx, rx, expected) in [(2000,1995,25), (30000,29999,1), (u64::MAX,u64::MAX-1,1), (1,0,10000), (1,1,0)] {
            assert_eq!(FunctionDispatcher::call("loss_basis_points_ceil", &[json!(tx), json!(rx)]).unwrap(), json!(expected));
        }
        assert_eq!(FunctionDispatcher::call("loss_basis_points_ceil", &[json!(0), json!(0)]), Err(InvalidArgument));
        assert_eq!(FunctionDispatcher::call("loss_basis_points_ceil", &[json!(1), json!(2)]), Err(InvalidArgument));
    }

    #[test]
    fn ipv4_prefix_membership_and_boundaries() {
        for (ip, cidr, expected) in [
            ("192.0.2.1","192.0.2.0/24",true), ("192.0.3.1","192.0.2.0/24",false),
            ("192.0.2.1","0.0.0.0/0",true), ("192.0.2.1","192.0.2.1/32",true),
            ("192.0.2.2","192.0.2.1/32",false)
        ] {
            assert_eq!(FunctionDispatcher::call("ipv4_in_subnet", &[json!(ip),json!(cidr)]).unwrap(),json!(expected));
        }
        for bad in ["192.0.2.0/33","::/0","192.0.2.0","bad/24"] {
            assert_eq!(FunctionDispatcher::call("ipv4_in_subnet", &[json!("192.0.2.1"),json!(bad)]),Err(InvalidArgument));
        }
    }

    #[test]
    fn nested_expressions_preserve_types_and_are_atomic() {
        let mut store = VariableStore::new();
        store.set("tx", json!(2000)).unwrap();
        store.set("rx", json!(1995)).unwrap();
        let expression = json!({"call":"multiply","args":[{"call":"subtract","args":[{"var":"tx"},{"var":"rx"}]},2]});
        FunctionDispatcher::evaluate_into(&mut store, "lost", &expression).unwrap();
        assert_eq!(store.get("lost").unwrap(), &json!(10));
        assert!(FunctionDispatcher::evaluate_into(&mut store,"lost",&json!({"call":"divide","args":[1,0]})).is_err());
        assert_eq!(store.get("lost").unwrap(), &json!(10));
        assert_eq!(FunctionDispatcher::evaluate(&store,&json!("${tx}")).unwrap(),json!("${tx}"));
    }

    #[test]
    fn rejects_unknown_functions_wrong_arity_and_invalid_shapes() {
        let store = VariableStore::new();
        assert_eq!(FunctionDispatcher::call("shell", &[]), Err(UnknownFunction));
        assert_eq!(FunctionDispatcher::call("add", &[json!(1)]), Err(Arity));
        for bad in [json!([]),json!({"var":1}),json!({"var":"x","extra":0}),json!({"call":"add","args":1}),json!({"call":"add","args":[],"extra":0})] {
            assert_eq!(FunctionDispatcher::evaluate(&store,&bad), Err(InvalidExpression));
        }
        assert_eq!(FunctionDispatcher::evaluate(&store,&json!({"var":"missing"})),Err(Variable(VariableError::Missing("missing".into()))));
    }

    #[test]
    fn bounded_depth_nodes_arguments_and_strings() {
        let store = VariableStore::new();
        let mut deep = json!(1);
        for _ in 0..=MAX_DEPTH { deep = json!({"call":"add","args":[deep,1]}); }
        assert_eq!(FunctionDispatcher::evaluate(&store,&deep), Err(Limit));
        let leaf = json!({"call":"concat","args":vec![json!("x"); 32]});
        let wide = json!({"call":"concat","args":vec![leaf; 5]});
        assert_eq!(FunctionDispatcher::evaluate(&store,&wide), Err(Limit));
        assert_eq!(FunctionDispatcher::call("concat",&vec![json!("x");MAX_ARGS+1]),Err(Limit));
        assert_eq!(FunctionDispatcher::call("concat",&[json!("x".repeat(MAX_STRING_BYTES)),json!("x")]),Err(Limit));
    }
}
