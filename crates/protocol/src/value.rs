use serde::{Deserialize, Serialize};

/// The three VRChat avatar parameter types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParamKind {
    Bool,
    Int,
    Float,
}

impl ParamKind {
    /// OSCQuery `TYPE` tag: `T` (bool), `i` (int), `f` (float).
    pub fn from_osc_type(tag: &str) -> Option<Self> {
        match tag {
            "T" | "F" => Some(Self::Bool),
            "i" => Some(Self::Int),
            "f" => Some(Self::Float),
            _ => None,
        }
    }

    pub fn default_value(self) -> Value {
        match self {
            Self::Bool => Value::Bool(false),
            Self::Int => Value::Int(0),
            Self::Float => Value::Float(0.0),
        }
    }
}

/// A typed parameter value. JSON: `{"type":"float","value":0.35}`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "lowercase")]
pub enum Value {
    Bool(bool),
    Int(i32),
    Float(f32),
}

impl Value {
    pub fn kind(self) -> ParamKind {
        match self {
            Self::Bool(_) => ParamKind::Bool,
            Self::Int(_) => ParamKind::Int,
            Self::Float(_) => ParamKind::Float,
        }
    }

    /// Converts to `kind` the way VRChat does when a parameter receives a value of another type.
    pub fn coerce(self, kind: ParamKind) -> Value {
        match (self, kind) {
            (v, k) if v.kind() == k => v,
            (Self::Bool(b), ParamKind::Int) => Self::Int(b as i32),
            (Self::Bool(b), ParamKind::Float) => Self::Float(if b { 1.0 } else { 0.0 }),
            (Self::Int(i), ParamKind::Bool) => Self::Bool(i != 0),
            (Self::Int(i), ParamKind::Float) => Self::Float(i as f32),
            (Self::Float(f), ParamKind::Bool) => Self::Bool(f != 0.0),
            (Self::Float(f), ParamKind::Int) => Self::Int(f.round() as i32),
            (v, _) => v,
        }
    }

    /// Makes the value safe to send: ints are 0..=255, floats are finite and -1..=1.
    pub fn sanitized(self) -> Value {
        match self {
            Self::Bool(b) => Self::Bool(b),
            Self::Int(i) => Self::Int(i.clamp(0, 255)),
            Self::Float(f) if f.is_finite() => Self::Float(f.clamp(-1.0, 1.0)),
            Self::Float(_) => Self::Float(0.0),
        }
    }

    pub fn as_f32(self) -> f32 {
        match self {
            Self::Bool(b) => b as i32 as f32,
            Self::Int(i) => i as f32,
            Self::Float(f) => f,
        }
    }
}

/// OSCQuery `ACCESS`: 1 read-only, 2 write-only, 3 read-write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    Read,
    Write,
    ReadWrite,
}

impl Access {
    pub fn from_osc(n: u64) -> Self {
        match n {
            1 => Self::Read,
            2 => Self::Write,
            _ => Self::ReadWrite,
        }
    }

    /// Whether a remote viewer could ever set it. VRChat built-ins are read-only.
    pub fn writable(self) -> bool {
        !matches!(self, Self::Read)
    }
}

/// One avatar parameter as the bridge reports it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParamInfo {
    pub name: String,
    pub kind: ParamKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    pub access: Access,
}
