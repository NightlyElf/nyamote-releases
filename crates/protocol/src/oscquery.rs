//! Reading and writing VRChat's avatar description, from OSCQuery (`GET /avatar`) or from the
//! fallback OSC config files in `%LocalLow%\VRChat\VRChat\OSC\usr_*\Avatars\avtr_*.json`.

use serde_json::{json, Map, Value as Json};

use crate::osc::{param_name, AVATAR_CHANGE, PARAM_PREFIX};
use crate::rules::{EYE_HEIGHT_ADDRESS, HEIGHT_PARAM};
use crate::{Access, ParamInfo, ParamKind, Value};

/// What VRChat says about the avatar now worn.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AvatarDesc {
    pub id: Option<String>,
    pub name: Option<String>,
    pub params: Vec<ParamInfo>,
}

/// Parse the OSCQuery node tree for `/avatar` (or the root `/`, which contains it).
pub fn parse_tree(root: &Json) -> AvatarDesc {
    let mut out = AvatarDesc::default();
    walk(root, &mut out);
    out.params.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

fn walk(node: &Json, out: &mut AvatarDesc) {
    let path = node.get("FULL_PATH").and_then(Json::as_str).unwrap_or("");
    if path == AVATAR_CHANGE {
        out.id = first_value(node).and_then(|v| v.as_str()).map(str::to_owned);
    } else if path == EYE_HEIGHT_ADDRESS {
        height(node, out);
    } else if let Some(name) = param_name(path) {
        if let Some(p) = param_from_node(name, node).filter(|p| !out.params.iter().any(|o| p.name == HEIGHT_PARAM && o.name == p.name)) {
            out.params.push(p);
        }
    }
    if let Some(children) = node.get("CONTENTS").and_then(Json::as_object) {
        for child in children.values() {
            walk(child, out);
        }
    }
}

/// The eye height has its own address besides the parameter, which not every avatar lists.
fn height(node: &Json, out: &mut AvatarDesc) {
    let Some(m) = first_value(node).and_then(Json::as_f64) else { return };
    let value = Some(Value::Float(m as f32));
    out.params.retain(|p| p.name != HEIGHT_PARAM);
    out.params.push(ParamInfo { name: HEIGHT_PARAM.to_owned(), kind: ParamKind::Float, value, access: Access::Read });
}

fn first_value(node: &Json) -> Option<&Json> {
    node.get("VALUE")?.as_array()?.first()
}

fn param_from_node(name: &str, node: &Json) -> Option<ParamInfo> {
    let kind = ParamKind::from_osc_type(node.get("TYPE")?.as_str()?)?;
    let access = match node.get("ACCESS").and_then(Json::as_u64) {
        Some(0) => return None,
        Some(n) => Access::from_osc(n),
        None => Access::ReadWrite,
    };
    let value = first_value(node).and_then(|v| json_to_value(v, kind));
    Some(ParamInfo { name: name.to_owned(), kind, value, access })
}

fn json_to_value(v: &Json, kind: ParamKind) -> Option<Value> {
    let raw = match v {
        Json::Bool(b) => Value::Bool(*b),
        Json::Number(n) if n.is_i64() => Value::Int(n.as_i64()? as i32),
        Json::Number(n) => Value::Float(n.as_f64()? as f32),
        _ => return None,
    };
    Some(raw.coerce(kind))
}

/// Parse a VRChat OSC config file (may start with a UTF-8 BOM).
pub fn parse_config_file(text: &str) -> Option<AvatarDesc> {
    let doc: Json = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let mut params = Vec::new();
    for p in doc.get("parameters")?.as_array()? {
        let Some(name) = p.get("name").and_then(Json::as_str) else { continue };
        let kind_of = |side: &str| {
            p.get(side)?.get("type")?.as_str().and_then(|t| match t {
                "Bool" => Some(ParamKind::Bool),
                "Int" => Some(ParamKind::Int),
                "Float" => Some(ParamKind::Float),
                _ => None,
            })
        };
        let (input, output) = (kind_of("input"), kind_of("output"));
        let Some(kind) = output.or(input) else { continue };
        let access = match (input.is_some(), output.is_some()) {
            (true, true) => Access::ReadWrite,
            (false, true) => Access::Read,
            _ => Access::Write,
        };
        params.push(ParamInfo { name: name.to_owned(), kind, value: None, access });
    }
    params.sort_by(|a, b| a.name.cmp(&b.name));
    Some(AvatarDesc {
        id: doc.get("id").and_then(Json::as_str).map(str::to_owned),
        name: doc.get("name").and_then(Json::as_str).map(str::to_owned),
        params,
    })
}

/// Build an OSCQuery `/avatar` node, as VRChat serves it (used by the simulator and tests).
pub fn build_tree(avatar_id: &str, params: &[(String, Value)]) -> Json {
    fn insert(node: &mut Map<String, Json>, parent: &str, parts: &[&str], value: Value) {
        let Some((part, rest)) = parts.split_first() else { return };
        let path = format!("{parent}/{part}");
        let entry = node
            .entry(part.to_string())
            .or_insert_with(|| json!({"FULL_PATH": path, "ACCESS": 0, "CONTENTS": {}}));
        if rest.is_empty() {
            let (tag, v) = match value {
                Value::Bool(b) => (if b { "T" } else { "F" }, json!(b)),
                Value::Int(n) => ("i", json!(n)),
                Value::Float(f) => ("f", json!(f)),
            };
            entry["ACCESS"] = json!(3);
            entry["TYPE"] = json!(tag);
            entry["VALUE"] = json!([v]);
        } else if let Some(children) = entry["CONTENTS"].as_object_mut() {
            insert(children, &path, rest, value);
        }
    }
    let mut root = Map::new();
    let base = PARAM_PREFIX.trim_end_matches('/');
    for (name, value) in params {
        let parts: Vec<&str> = name.split('/').collect();
        insert(&mut root, base, &parts, *value);
    }
    json!({
        "FULL_PATH": "/avatar",
        "ACCESS": 0,
        "CONTENTS": {
            "change": {"FULL_PATH": AVATAR_CHANGE, "ACCESS": 3, "TYPE": "s", "VALUE": [avatar_id]},
            "parameters": {"FULL_PATH": "/avatar/parameters", "ACCESS": 0, "CONTENTS": root},
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_eye_height_is_read_once() {
        for listed in [vec![], vec![(HEIGHT_PARAM.to_owned(), Value::Float(1.0))]] {
            let mut tree = build_tree("avtr_x", &listed);
            tree["CONTENTS"]["eyeheight"] = json!({"FULL_PATH": EYE_HEIGHT_ADDRESS, "ACCESS": 3, "TYPE": "f", "VALUE": [1.5]});
            let desc = parse_tree(&tree);
            assert_eq!(desc.params.len(), 1);
            assert_eq!((desc.params[0].value, desc.params[0].access), (Some(Value::Float(1.5)), Access::Read));
        }
    }

    #[test]
    fn tree_round_trip() {
        let params = vec![
            ("Hat".to_owned(), Value::Bool(true)),
            ("Outfit".to_owned(), Value::Int(2)),
            ("FT/v2/JawOpen".to_owned(), Value::Float(0.25)),
        ];
        let tree = build_tree("avtr_x", &params);
        let desc = parse_tree(&tree);
        assert_eq!(desc.id.as_deref(), Some("avtr_x"));
        let names: Vec<_> = desc.params.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["FT/v2/JawOpen", "Hat", "Outfit"]);
        assert_eq!(desc.params[1].value, Some(Value::Bool(true)));
        assert_eq!(desc.params[2].value, Some(Value::Int(2)));
        assert_eq!(desc.params[0].kind, ParamKind::Float);
    }

    #[test]
    fn vrchat_shaped_tree() {
        let tree: Json = serde_json::from_str(
            r#"{"FULL_PATH":"/","ACCESS":0,"CONTENTS":{"avatar":{"FULL_PATH":"/avatar","ACCESS":0,"CONTENTS":{
              "change":{"FULL_PATH":"/avatar/change","ACCESS":3,"TYPE":"s","VALUE":["avtr_a"]},
              "parameters":{"FULL_PATH":"/avatar/parameters","ACCESS":0,"CONTENTS":{
                "Tail":{"FULL_PATH":"/avatar/parameters/Tail","ACCESS":3,"TYPE":"f","VALUE":[0.5]},
                "IsLocal":{"FULL_PATH":"/avatar/parameters/IsLocal","ACCESS":1,"TYPE":"T","VALUE":[true]},
                "Weird":{"FULL_PATH":"/avatar/parameters/Weird","ACCESS":3,"TYPE":"s","VALUE":["x"]}}}}}}}"#,
        )
        .unwrap();
        let d = parse_tree(&tree);
        assert_eq!(d.id.as_deref(), Some("avtr_a"));
        assert_eq!(d.params.len(), 2);
        assert_eq!(d.params[0].access, Access::Read);
        assert_eq!(d.params[1].value, Some(Value::Float(0.5)));
    }

    #[test]
    fn config_file() {
        let text = "\u{feff}{\"id\":\"avtr_b\",\"name\":\"Fox\",\"parameters\":[\
            {\"name\":\"Hat\",\"input\":{\"address\":\"/avatar/parameters/Hat\",\"type\":\"Bool\"},\
             \"output\":{\"address\":\"/avatar/parameters/Hat\",\"type\":\"Bool\"}},\
            {\"name\":\"VelocityX\",\"output\":{\"address\":\"/avatar/parameters/VelocityX\",\"type\":\"Float\"}}]}";
        let d = parse_config_file(text).unwrap();
        assert_eq!(d.name.as_deref(), Some("Fox"));
        assert_eq!(d.params[0].access, Access::ReadWrite);
        assert_eq!(d.params[1].access, Access::Read);
    }
}
