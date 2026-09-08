use crate::domain::capability::ApiCapability;
use url::Url;

pub fn effective_address<'a>(common: &'a str, override_url: &'a str) -> Result<&'a str, String> {
    let value = if override_url.trim().is_empty() {
        common.trim()
    } else {
        override_url.trim()
    };
    if value.is_empty() {
        return Err("请填写公共请求地址或协议覆盖地址".into());
    }
    parse_http_url(value, "API 地址必须是有效的 HTTP(S) URL")?;
    Ok(value)
}

pub fn capability_url(
    address: &str,
    full_url: bool,
    capability: ApiCapability,
) -> Result<Url, String> {
    let mut url = parse_http_url(address.trim(), "API 地址无效")?;
    if full_url {
        return Ok(url);
    }
    let target = match capability {
        ApiCapability::OpenAiResponses => &["v1", "responses"][..],
        ApiCapability::OpenAiChatCompletions => &["v1", "chat", "completions"][..],
        ApiCapability::OpenAiImageGeneration => &["v1", "images", "generations"][..],
        ApiCapability::AnthropicMessages => &["v1", "messages"][..],
    };
    append_with_longest_overlap(&mut url, target)?;
    Ok(url)
}

pub fn models_url(address: &str, full_url: bool) -> Result<Url, String> {
    if full_url {
        return Err("完整 URL 模式不自动推导模型列表地址".into());
    }
    let mut url = parse_http_url(address.trim(), "API 地址无效")?;
    append_with_longest_overlap(&mut url, &["v1", "models"])?;
    Ok(url)
}

pub fn forward_url(address: &str, full_url: bool, path_and_query: &str) -> Result<Url, String> {
    let mut url = parse_http_url(address.trim(), "API 地址无效")?;
    if full_url {
        return Ok(url);
    }

    let (path, query) = path_and_query
        .split_once('?')
        .map_or((path_and_query, None), |(path, query)| (path, Some(query)));
    let target = path
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect::<Vec<_>>();
    append_with_longest_overlap(&mut url, &target)?;
    url.set_query(query.filter(|value| !value.is_empty()));
    Ok(url)
}

fn parse_http_url(value: &str, message: &str) -> Result<Url, String> {
    let url = Url::parse(value).map_err(|_| message.to_string())?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(message.to_string());
    }
    Ok(url)
}

fn is_version_segment(segment: &str) -> bool {
    let normalized = segment.to_ascii_lowercase();
    let Some(rest) = normalized.strip_prefix('v') else {
        return false;
    };
    let mut digits = rest.chars();
    if !digits.next().is_some_and(|ch| ch.is_ascii_digit()) {
        return false;
    }
    digits.all(|ch| ch.is_ascii_alphanumeric())
}

fn append_with_longest_overlap(url: &mut Url, target: &[&str]) -> Result<(), String> {
    let existing = url
        .path_segments()
        .ok_or_else(|| "API 地址无效".to_string())?
        .filter(|segment| !segment.is_empty())
        .map(str::to_string)
        .collect::<Vec<_>>();
    let overlap = (0..=existing.len().min(target.len()))
        .rev()
        .find(|length| {
            existing[existing.len() - length..]
                .iter()
                .map(String::as_str)
                .eq(target[..*length].iter().copied())
        })
        .unwrap_or(0);
    // 供应商可能使用 `/v3` 等自己的 API 版本段。目标路径里的默认 `/v1`
    // 只表示标准路径版本；此时保留供应商版本段，只追加其后的能力路径。
    let replace_default_version = overlap == 0
        && !target.is_empty()
        && is_version_segment(existing.last().map(String::as_str).unwrap_or_default())
        && is_version_segment(target[0]);
    let append_from = if replace_default_version { 1 } else { overlap };
    let mut segments = existing;
    segments.extend(
        target[append_from..]
            .iter()
            .map(|segment| (*segment).to_string()),
    );
    url.set_query(None);
    url.set_fragment(None);
    let mut path = url
        .path_segments_mut()
        .map_err(|_| "API 地址无效".to_string())?;
    path.clear();
    path.extend(segments.iter().map(String::as_str));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{capability_url, effective_address, forward_url, models_url};
    use crate::domain::capability::ApiCapability;

    #[test]
    fn inherits_common_address_and_respects_full_url() {
        assert_eq!(
            effective_address("https://api.example.com", "").unwrap(),
            "https://api.example.com"
        );
        assert_eq!(
            effective_address("https://api.example.com", "https://openai.example.com/v1").unwrap(),
            "https://openai.example.com/v1"
        );
        assert_eq!(
            capability_url(
                "https://api.example.com",
                false,
                ApiCapability::OpenAiResponses
            )
            .unwrap()
            .as_str(),
            "https://api.example.com/v1/responses"
        );
        assert_eq!(
            capability_url(
                "https://api.example.com/v1",
                false,
                ApiCapability::OpenAiResponses
            )
            .unwrap()
            .as_str(),
            "https://api.example.com/v1/responses"
        );
        assert_eq!(
            capability_url(
                "https://api.example.com/vendor/v1/chat/completions",
                false,
                ApiCapability::OpenAiChatCompletions
            )
            .unwrap()
            .as_str(),
            "https://api.example.com/vendor/v1/chat/completions"
        );
        assert_eq!(
            capability_url(
                "https://api.example.com/v1/messages",
                true,
                ApiCapability::AnthropicMessages
            )
            .unwrap()
            .as_str(),
            "https://api.example.com/v1/messages"
        );
        assert_eq!(
            models_url("https://api.example.com", false)
                .unwrap()
                .as_str(),
            "https://api.example.com/v1/models"
        );
        assert_eq!(
            models_url("https://api.example.com/v1", false)
                .unwrap()
                .as_str(),
            "https://api.example.com/v1/models"
        );
        assert_eq!(
            models_url("https://api.example.com/v1/responses", true).unwrap_err(),
            "完整 URL 模式不自动推导模型列表地址"
        );
        assert_eq!(
            forward_url("https://api.example.com", false, "/v1/responses?beta=true")
                .unwrap()
                .as_str(),
            "https://api.example.com/v1/responses?beta=true"
        );
        assert_eq!(
            forward_url("https://api.example.com/v1", false, "/v1/responses")
                .unwrap()
                .as_str(),
            "https://api.example.com/v1/responses"
        );
        assert_eq!(
            forward_url(
                "https://api.example.com/custom/final?fixed=1",
                true,
                "/v1/responses"
            )
            .unwrap()
            .as_str(),
            "https://api.example.com/custom/final?fixed=1"
        );
    }

    #[test]
    fn replaces_default_version_with_vendor_base_version() {
        assert_eq!(
            capability_url(
                "https://ark.cn-beijing.volces.com/api/coding/v3",
                false,
                ApiCapability::OpenAiResponses
            )
            .unwrap()
            .as_str(),
            "https://ark.cn-beijing.volces.com/api/coding/v3/responses"
        );
        assert_eq!(
            capability_url(
                "https://ark.cn-beijing.volces.com/api/coding/v3/",
                false,
                ApiCapability::OpenAiChatCompletions
            )
            .unwrap()
            .as_str(),
            "https://ark.cn-beijing.volces.com/api/coding/v3/chat/completions"
        );
        assert_eq!(
            capability_url(
                "https://api.example.com/vendor/v2",
                false,
                ApiCapability::AnthropicMessages
            )
            .unwrap()
            .as_str(),
            "https://api.example.com/vendor/v2/messages"
        );
        assert_eq!(
            models_url("https://api.example.com/api/v3", false)
                .unwrap()
                .as_str(),
            "https://api.example.com/api/v3/models"
        );
        assert_eq!(
            forward_url(
                "https://ark.cn-beijing.volces.com/api/coding/v3",
                false,
                "/v1/chat/completions?beta=true"
            )
            .unwrap()
            .as_str(),
            "https://ark.cn-beijing.volces.com/api/coding/v3/chat/completions?beta=true"
        );
    }

    #[test]
    fn rejects_missing_effective_address() {
        assert_eq!(
            effective_address("", "").unwrap_err(),
            "请填写公共请求地址或协议覆盖地址"
        );
    }
}
