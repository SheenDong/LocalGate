pub fn render_template(template: &str, base_url: &str, api_key: &str) -> Result<String, String> {
    let mut rendered = String::with_capacity(template.len() + base_url.len() + api_key.len());
    let mut remaining = template;
    while let Some(start) = remaining.find("{{") {
        rendered.push_str(&remaining[..start]);
        let after_start = &remaining[start + 2..];
        let Some(end) = after_start.find("}}") else {
            return Err("模板变量格式无效".into());
        };
        match &after_start[..end] {
            "baseUrl" => rendered.push_str(base_url.trim().trim_end_matches('/')),
            "apiKey" => rendered.push_str(api_key),
            _ => return Err("仅支持 {{baseUrl}} 和 {{apiKey}} 变量".into()),
        }
        remaining = &after_start[end + 2..];
    }
    rendered.push_str(remaining);
    Ok(rendered)
}

#[cfg(test)]
mod tests {
    use super::render_template;

    #[test]
    fn expands_only_approved_variables_without_exposing_the_secret() {
        let rendered = render_template(
            "{{baseUrl}}/user/balance",
            "https://api.example.com",
            "sk-secret",
        )
        .unwrap();
        assert_eq!(rendered, "https://api.example.com/user/balance");
        let error =
            render_template("{{unknown}}", "https://api.example.com", "sk-secret").unwrap_err();
        assert!(!error.contains("sk-secret"));
    }
}
