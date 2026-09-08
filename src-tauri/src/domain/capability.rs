use crate::domain::provider::Protocol;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ApiCapability {
    #[serde(rename = "openai_responses")]
    OpenAiResponses,
    #[serde(rename = "openai_chat_completions")]
    OpenAiChatCompletions,
    #[serde(rename = "openai_image_generation")]
    OpenAiImageGeneration,
    #[serde(rename = "anthropic_messages")]
    AnthropicMessages,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProbeStatus {
    Success,
    NetworkFailure,
    AuthenticationFailure,
    PathUnsupported,
    ModelUnavailable,
    RateLimited,
    UpstreamFailure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ModelSource {
    #[default]
    Discovered,
    Manual,
}

impl ApiCapability {
    pub fn protocol(self) -> Protocol {
        match self {
            Self::OpenAiResponses | Self::OpenAiChatCompletions | Self::OpenAiImageGeneration => {
                Protocol::OpenAi
            }
            Self::AnthropicMessages => Protocol::Anthropic,
        }
    }

    pub fn for_client(client_id: &str) -> Option<Self> {
        match client_id {
            "codex" => Some(Self::OpenAiResponses),
            "opencode" => Some(Self::OpenAiChatCompletions),
            "claude" => Some(Self::AnthropicMessages),
            "claude_desktop" => Some(Self::AnthropicMessages),
            _ => None,
        }
    }

    pub fn from_request(protocol: Protocol, path_and_query: &str) -> Option<Self> {
        let path = path_and_query
            .split_once('?')
            .map_or(path_and_query, |(path, _)| path);
        match (protocol, path.trim_end_matches('/')) {
            (Protocol::OpenAi, "/v1/responses") => Some(Self::OpenAiResponses),
            (Protocol::OpenAi, "/v1/chat/completions") => Some(Self::OpenAiChatCompletions),
            (Protocol::OpenAi, "/v1/images/generations") => Some(Self::OpenAiImageGeneration),
            (Protocol::Anthropic, "/v1/messages") => Some(Self::AnthropicMessages),
            _ => None,
        }
    }

    pub fn path_segments(self) -> &'static [&'static str] {
        match self {
            Self::OpenAiResponses => &["responses"],
            Self::OpenAiChatCompletions => &["chat", "completions"],
            Self::OpenAiImageGeneration => &["v1", "images", "generations"],
            Self::AnthropicMessages => &["v1", "messages"],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ApiCapability;
    use crate::domain::provider::Protocol;

    #[test]
    fn serializes_capabilities_using_the_frontend_contract() {
        assert_eq!(
            serde_json::to_value(ApiCapability::OpenAiResponses).unwrap(),
            "openai_responses"
        );
        assert_eq!(
            serde_json::to_value(ApiCapability::OpenAiChatCompletions).unwrap(),
            "openai_chat_completions"
        );
        assert_eq!(
            serde_json::to_value(ApiCapability::AnthropicMessages).unwrap(),
            "anthropic_messages"
        );
    }

    #[test]
    fn serializes_capabilities_with_the_shared_api_contract_names() {
        let cases = [
            (ApiCapability::OpenAiResponses, "\"openai_responses\""),
            (
                ApiCapability::OpenAiChatCompletions,
                "\"openai_chat_completions\"",
            ),
            (ApiCapability::AnthropicMessages, "\"anthropic_messages\""),
        ];

        for (capability, expected_json) in cases {
            assert_eq!(serde_json::to_string(&capability).unwrap(), expected_json);
            assert_eq!(
                serde_json::from_str::<ApiCapability>(expected_json).unwrap(),
                capability
            );
        }
    }

    #[test]
    fn maps_clients_and_paths_to_exact_capabilities() {
        assert_eq!(
            ApiCapability::for_client("codex"),
            Some(ApiCapability::OpenAiResponses)
        );
        assert_eq!(
            ApiCapability::for_client("opencode"),
            Some(ApiCapability::OpenAiChatCompletions)
        );
        assert_eq!(
            ApiCapability::for_client("claude"),
            Some(ApiCapability::AnthropicMessages)
        );
        assert_eq!(
            ApiCapability::for_client("claude_desktop"),
            Some(ApiCapability::AnthropicMessages)
        );
        assert_eq!(
            ApiCapability::from_request(Protocol::OpenAi, "/v1/responses?beta=true"),
            Some(ApiCapability::OpenAiResponses)
        );
        assert_eq!(
            ApiCapability::from_request(Protocol::OpenAi, "/v1/chat/completions"),
            Some(ApiCapability::OpenAiChatCompletions)
        );
        assert_eq!(
            ApiCapability::from_request(Protocol::Anthropic, "/v1/messages"),
            Some(ApiCapability::AnthropicMessages)
        );
        assert_eq!(
            ApiCapability::from_request(Protocol::OpenAi, "/v1/messages"),
            None
        );
        assert_eq!(
            ApiCapability::from_request(Protocol::OpenAi, "/v1/unknown"),
            None
        );
    }

    #[test]
    fn serializes_capabilities_with_the_public_wire_names() {
        assert_eq!(
            serde_json::to_string(&ApiCapability::OpenAiResponses).unwrap(),
            "\"openai_responses\""
        );
        assert_eq!(
            serde_json::to_string(&ApiCapability::OpenAiChatCompletions).unwrap(),
            "\"openai_chat_completions\""
        );
        assert_eq!(
            serde_json::to_string(&ApiCapability::AnthropicMessages).unwrap(),
            "\"anthropic_messages\""
        );
    }
}
