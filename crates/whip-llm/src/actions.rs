//! The actions a model can propose, as cloudllm tools, and the policy that
//! gates them.
//!
//! Whip does not re-invent tool calling: actions are cloudllm tools in a
//! [`ToolRegistry`], the model calls them with cloudllm's text protocol
//! (`{"tool_call": {"name": ..., "parameters": ...}}`), `BasicPlanner`
//! detects the call and asks a [`PolicyEngine`] before running anything.
//!
//! | Tool | From | Runs |
//! |------|------|------|
//! | `open_app` | Whip ([`CustomToolProtocol`]) | not yet (needs the per-OS action layer) |
//! | `open_url` | Whip ([`CustomToolProtocol`]) | not yet |
//! | `bash` | cloudllm `BashProtocol` (macOS, Linux) | gated by the policy |
//!
//! Until the confirmation UI exists, [`ProposalPolicy`] denies every call
//! and records it, so a request yields the **proposed action** (tool name
//! plus JSON parameters) and nothing on the machine changes.
//!
//! # Examples
//!
//! ```
//! # #[tokio::main(flavor = "current_thread")]
//! # async fn main() {
//! let tools = whip_llm::actions::registry().await;
//! let names: Vec<_> = tools.list_tools().iter().map(|t| t.name.clone()).collect();
//! assert!(names.contains(&"open_app".to_string()));
//! assert!(names.contains(&"open_url".to_string()));
//! # }
//! ```

use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use cloudllm::planner::{PlannerResult, PolicyDecision, PolicyEngine, ToolCallRequest};
use cloudllm::tool_protocol::{
    ToolMetadata, ToolParameter, ToolParameterType, ToolRegistry, ToolResult,
};
use cloudllm::tool_protocols::CustomToolProtocol;

/// Protocol name Whip's own action tools are registered under.
///
/// # Examples
///
/// ```
/// assert_eq!(whip_llm::actions::ACTIONS_PROTOCOL, "whip-actions");
/// ```
pub const ACTIONS_PROTOCOL: &str = "whip-actions";

/// Why [`ProposalPolicy`] refuses to run anything yet.
///
/// # Examples
///
/// ```
/// assert!(whip_llm::actions::DRY_RUN_REASON.contains("not run"));
/// ```
pub const DRY_RUN_REASON: &str =
    "not run: Whip only proposes actions until its action layer and confirmation prompt exist";

/// Every action tool Whip offers on this OS.
pub async fn registry() -> ToolRegistry {
    let actions = Arc::new(CustomToolProtocol::new());
    let not_yet = |name: &'static str| {
        Arc::new(move |_params: serde_json::Value| {
            Ok(ToolResult::failure(format!(
                "{name} is not implemented yet on this OS"
            )))
        })
    };
    actions
        .register_tool(
            ToolMetadata::new("open_app", "Open (or switch to) an application by name")
                .with_parameter(
                    ToolParameter::new("app", ToolParameterType::String)
                        .with_description("Application name, e.g. \"Terminal\" or \"Firefox\"")
                        .required(),
                ),
            not_yet("open_app"),
        )
        .await;
    actions
        .register_tool(
            ToolMetadata::new("open_url", "Open a URL in the default browser").with_parameter(
                ToolParameter::new("url", ToolParameterType::String)
                    .with_description("Absolute http(s) URL")
                    .required(),
            ),
            not_yet("open_url"),
        )
        .await;
    let mut registry = ToolRegistry::empty();
    // Registering a fresh local protocol cannot fail.
    let _ = registry.add_protocol(ACTIONS_PROTOCOL, actions).await;
    #[cfg(unix)]
    {
        use cloudllm::tool_protocols::BashProtocol;
        use cloudllm::tools::bash::{BashTool, Platform};
        let platform = if cfg!(target_os = "macos") {
            Platform::macOS
        } else {
            Platform::Linux
        };
        let bash = Arc::new(BashProtocol::new(Arc::new(BashTool::new(platform))));
        let _ = registry.add_protocol("bash", bash).await;
    }
    registry
}

/// A [`PolicyEngine`] that runs nothing and remembers what was proposed.
///
/// # Examples
///
/// ```
/// use cloudllm::planner::{PolicyDecision, PolicyEngine, ToolCallRequest};
/// use whip_llm::actions::ProposalPolicy;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
/// let policy = ProposalPolicy::default();
/// let call = ToolCallRequest { name: "open_app".into(), parameters: serde_json::json!({"app": "Terminal"}) };
/// assert!(matches!(policy.allow_tool_call(&call).await?, PolicyDecision::Deny(_)));
/// assert_eq!(policy.take()[0].name, "open_app");
/// assert!(policy.take().is_empty());
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Default)]
pub struct ProposalPolicy {
    proposals: Mutex<Vec<ToolCallRequest>>,
}

impl ProposalPolicy {
    /// Returns and forgets the proposals recorded so far.
    pub fn take(&self) -> Vec<ToolCallRequest> {
        std::mem::take(
            &mut *self
                .proposals
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        )
    }
}

#[async_trait]
impl PolicyEngine for ProposalPolicy {
    async fn allow_tool_call(&self, call: &ToolCallRequest) -> PlannerResult<PolicyDecision> {
        self.proposals
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(call.clone());
        Ok(PolicyDecision::Deny(DRY_RUN_REASON.to_owned()))
    }
}

/// How proposals are shown to the user.
///
/// # Examples
///
/// ```
/// use cloudllm::planner::ToolCallRequest;
///
/// let call = ToolCallRequest { name: "open_app".into(), parameters: serde_json::json!({"app": "Terminal"}) };
/// assert_eq!(
///     whip_llm::actions::describe(&[call]),
///     "Proposed action: open_app {\"app\":\"Terminal\"}\n(not run: Whip only proposes actions until its action layer and confirmation prompt exist)"
/// );
/// ```
pub fn describe(proposals: &[ToolCallRequest]) -> String {
    let mut text = String::new();
    for call in proposals {
        text.push_str("Proposed action: ");
        text.push_str(&call.name);
        text.push(' ');
        text.push_str(&call.parameters.to_string());
        text.push('\n');
    }
    text.push('(');
    text.push_str(DRY_RUN_REASON);
    text.push(')');
    text
}
