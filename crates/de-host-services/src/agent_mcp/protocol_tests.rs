use serde_json::{json, Value};

use super::*;

fn listed(schema: Value) -> Option<Result<ServerTool, Unsupported>> {
    server_tool(&json!({ "name": "t", "inputSchema": schema }))
}

#[test]
fn every_offered_schema_is_an_object_with_properties() {
    for schema in [
        json!({}),
        json!(7),
        json!({ "type": "string" }),
        json!({ "type": ["object", "null"], "properties": null }),
        json!({ "properties": { "a": { "anyOf": [{ "type": "string" }] } } }),
        json!({ "description": "x".repeat(limits::SCHEMA_BYTES) }),
    ] {
        let tool = listed(schema.clone()).unwrap().expect("offered");
        let offered: Value = serde_json::from_str(&tool.input_schema).unwrap();
        assert_eq!(offered["type"], "object", "{schema}");
        assert!(offered["properties"].is_object(), "{schema}");
        assert!(tool.input_schema.len() <= limits::SCHEMA_BYTES);
        if let Some(inner) = schema.pointer("/properties/a") {
            assert_eq!(&offered["properties"]["a"], inner, "kept as it is");
        }
    }
}

/// One such tool makes a provider refuse the whole request.
#[test]
fn a_tool_with_alternatives_at_the_top_is_left_out() {
    for key in ["anyOf", "oneOf", "allOf"] {
        let schema = json!({ "type": "object", key: [{ "required": ["a"] }] });
        assert_eq!(listed(schema), Some(Err(Unsupported)), "{key}");
    }
    assert_eq!(server_tool(&json!({ "inputSchema": {} })), None);
}
