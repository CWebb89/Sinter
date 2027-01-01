use super::{Protocol, Reply, Request, stream, wire};
use serde_json::{Value, json};
fn parse(protocol: Protocol, events: &[Value]) -> anyhow::Result<Reply> {
    let data = events
        .iter()
        .map(|v| format!("data: {v}\r\n\r\n"))
        .collect::<String>();
    stream::decode(protocol, data.as_bytes(), &mut |_| {}, "")
}

#[test]
fn messages_interleaving_cache_usage_and_truncation() {
    let mut events = vec![
        json!({"type":"message_start","message":{"role":"assistant","content":[],"usage":{"input_tokens":7,"cache_read_input_tokens":8}}}),
        json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"a","name":"describe","input":{}}}),
        json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"b","name":"search","input":{}}}),
        json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"query\":"}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"id\":\"file.read\"}"}}),
        json!({"type":"content_block_stop","index":0}),
        json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"\"read\"}"}}),
        json!({"type":"content_block_stop","index":1}),
        json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":10}}),
        json!({"type":"message_stop"}),
    ];
    for i in 0..events.len() {
        assert!(parse(Protocol::Messages, &events[..i]).is_err());
    }
    let mut malformed = events.clone();
    malformed[0]["message"]["usage"] = json!("invalid");
    assert!(parse(Protocol::Messages, &malformed).is_err());
    let reply = parse(Protocol::Messages, &events).unwrap();
    assert_eq!(reply.usage, Some(25));
    assert_eq!(reply.calls[1].arguments, r#"{"query":"read"}"#);
    events[8]["delta"]["stop_reason"] = json!("max_tokens");
    assert!(parse(Protocol::Messages, &events).is_err());
    events[8]["delta"]["stop_reason"] = json!("tool_use");
    events[6]["index"] = json!(0);
    assert!(parse(Protocol::Messages, &events).is_err());
}

#[test]
fn responses_requires_consistent_calls_and_completed_snapshot() {
    let mut events = vec![];
    let mut output = vec![];
    for i in 0..2 {
        let mut call = json!({"id":format!("item{i}"),"call_id":format!("call{i}"),"type":"function_call","name":"invoke","arguments":"","status":"in_progress"});
        events.push(json!({"type":"response.output_item.added","output_index":i,"item":call}));
        call["arguments"] = json!("{}");
        call["status"] = json!("completed");
        output.push(call);
    }
    for part in ["{", "}"] {
        for (i, c) in output.iter().enumerate() {
            events.push(json!({"type":"response.function_call_arguments.delta","output_index":i,"item_id":c["id"],"delta":part}));
        }
    }
    for (i, c) in output.iter().enumerate() {
        events.push(json!({"type":"response.function_call_arguments.done","output_index":i,"item_id":c["id"],"arguments":"{}"}));
        events.push(json!({"type":"response.output_item.done","output_index":i,"item":c}));
    }
    events.push(json!({"type":"response.completed","response":{"output":output,"status":"completed","usage":{"total_tokens":21}}}));
    for i in 0..events.len() {
        assert!(parse(Protocol::Responses, &events[..i]).is_err());
    }
    let reply = parse(Protocol::Responses, &events).unwrap();
    assert_eq!(reply.usage, Some(21));
    assert_eq!(reply.calls[1].id, "call1");
    for (i, k, bad) in [
        (3, "item_id", "wrong"),
        (6, "arguments", "{"),
        (10, "type", "response.incomplete"),
    ] {
        let mut broken = events.clone();
        broken[i][k] = json!(bad);
        assert!(parse(Protocol::Responses, &broken).is_err());
    }
    events.last_mut().unwrap()["response"]["output"][0]["call_id"] = json!("swapped");
    assert!(parse(Protocol::Responses, &events).is_err());
}

#[test]
fn v1_correlated_history_translates_without_rewriting() {
    let messages = [
        json!({"role":"system","content":"rules"}),
        json!({"role":"user","content":"task"}),
        json!({"role":"assistant","content":"checking","tool_calls":[
            {"type":"function","id":"x","function":{"name":"invoke","arguments":"{}"}},
            {"type":"function","id":"y","function":{"name":"search","arguments":"{}"}}]}),
        json!({"role":"tool","content":"{}","tool_call_id":"x"}),
        json!({"role":"tool","content":"{\"status\":\"error\"}","tool_call_id":"y"}),
    ];
    let r = Request {
        messages: &messages,
        tools: &crate::fabric::gateway(),
        turn: 1,
        round: 2,
    };
    let body = |p| wire::body(p, "chosen", &r, false, 2048).unwrap();
    let a = body(Protocol::Messages);
    assert_eq!(a["system"], "rules");
    assert_eq!(a["messages"][1]["content"][2]["id"], "y");
    assert_eq!(a["messages"][2]["content"][0]["tool_use_id"], "x");
    assert_eq!(a["messages"][2]["content"][1]["is_error"], true);
    let o = body(Protocol::Responses);
    assert_eq!(o["instructions"], "rules");
    assert_eq!(o["input"][2]["call_id"], "x");
    assert_eq!(o["input"][5]["call_id"], "y");
    assert_eq!(o["input"][5]["type"], "function_call_output");
    assert_eq!(body(Protocol::Chat)["messages"], json!(messages));
    assert!(wire::body(Protocol::Messages, "chosen", &r, true, 2048).is_err());
}

#[test]
fn reflected_credentials_never_reach_stream_callback() {
    let mut output = String::new();
    let data = "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"prefix secret-\"}}]}\n\ndata: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"marker\"}}]}\n\n";
    assert!(
        stream::decode(
            Protocol::Chat,
            data.as_bytes(),
            &mut |s| output.push_str(s),
            "secret-marker"
        )
        .is_err()
    );
    assert!(!output.contains("secret"));
}
