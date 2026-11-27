//! GBNF grammars that keep a local model's tool calls well-formed.
//!
//! cloudllm's planner (`BasicPlanner`) and agents use a text protocol for
//! tools: the model either answers in prose or replies with exactly
//! `{"tool_call": {"name": "...", "parameters": {...}}}`. A small local model
//! sometimes gets that JSON slightly wrong (a missing brace, an invented
//! tool), and the planner then silently treats the call as prose. With a
//! grammar the engine can only sample valid output:
//!
//! - [`reply_or_tool_call`]: prose that does not start with `{`, **or** a
//!   tool call naming one of the registered tools with a JSON object of
//!   parameters. Used for every planner turn when tools are registered.
//! - [`tool_call_only`]: a tool call and nothing else. Used when cloudllm
//!   asks for native tool calling (`send_message` with `tools`).
//!
//! # Examples
//!
//! ```
//! use cloudllm::ToolDefinition;
//! use whip_llm::grammar;
//!
//! let tools = [ToolDefinition {
//!     name: "open_app".into(),
//!     description: "Open an app".into(),
//!     parameters_schema: serde_json::json!({"type": "object"}),
//! }];
//! let gbnf = grammar::reply_or_tool_call(&tools);
//! assert!(gbnf.starts_with("root ::= reply | toolcall\n"));
//! assert!(gbnf.contains(r#"toolname ::= "\"open_app\"""#));
//! ```

use cloudllm::ToolDefinition;

/// JSON values, after llama.cpp's `grammars/json.gbnf`, with bounded
/// whitespace so a model cannot loop on blanks.
const JSON_RULES: &str = r#"value ::= object | array | string | number | ("true" | "false" | "null") ws
object ::= "{" ws ( string ":" ws value ( "," ws string ":" ws value )* )? "}" ws
array ::= "[" ws ( value ( "," ws value )* )? "]" ws
string ::= "\"" ( [^"\\\x7F\x00-\x1F] | "\\" ( ["\\/bfnrt] | "u" [0-9a-fA-F] [0-9a-fA-F] [0-9a-fA-F] [0-9a-fA-F] ) )* "\"" ws
number ::= "-"? ( [0-9] | [1-9] [0-9]* ) ( "." [0-9]+ )? ( [eE] [-+]? [0-9]+ )? ws
ws ::= ( " " | "\n" [ \t]* )?
"#;

/// The call is pinned to cloudllm's exact layout, `{"tool_call": {"name": ...`,
/// because `BasicPlanner` finds calls by that literal prefix.
const TOOL_CALL_RULE: &str = r#"toolcall ::= "{\"tool_call\": {\"name\": " toolname ", \"parameters\": " object "}}"
"#;

/// Prose (not starting with `{` or whitespace) or a tool call.
pub fn reply_or_tool_call(tools: &[ToolDefinition]) -> String {
    format!(
        "root ::= reply | toolcall\nreply ::= [^{{ \\t\\n\\x00] [^\\x00]*\n{TOOL_CALL_RULE}{}\n{JSON_RULES}",
        tool_names(tools)
    )
}

/// Exactly one tool call.
///
/// # Examples
///
/// ```
/// let gbnf = whip_llm::grammar::tool_call_only(&[]);
/// assert!(gbnf.starts_with("root ::= toolcall\n"));
/// // With no tools any JSON string is accepted as the name.
/// assert!(gbnf.contains("toolname ::= string"));
/// ```
pub fn tool_call_only(tools: &[ToolDefinition]) -> String {
    format!(
        "root ::= toolcall\n{TOOL_CALL_RULE}{}\n{JSON_RULES}",
        tool_names(tools)
    )
}

fn tool_names(tools: &[ToolDefinition]) -> String {
    if tools.is_empty() {
        return "toolname ::= string".to_owned();
    }
    let names: Vec<String> = tools
        .iter()
        .map(|t| literal(&serde_json::Value::String(t.name.clone()).to_string()))
        .collect();
    format!("toolname ::= {}", names.join(" | "))
}

/// A GBNF string literal matching `text` exactly.
///
/// # Examples
///
/// ```
/// assert_eq!(whip_llm::grammar::literal(r#""a""#), r#""\"a\"""#);
/// assert_eq!(whip_llm::grammar::literal("x\ny"), r#""x\ny""#);
/// ```
pub fn literal(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\x{:02X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
