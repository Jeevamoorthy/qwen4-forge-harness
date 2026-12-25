use url::Url;

/// Allow only HTTP(S) URLs without embedded credentials.
pub fn validate_http_url(raw: &str) -> Result<Url, String> {
    let parsed = Url::parse(raw.trim()).map_err(|e| format!("Invalid URL: {e}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(format!("Blocked URL scheme: {}", parsed.scheme()));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("URLs with embedded credentials are not allowed.".into());
    }
    Ok(parsed)
}

#[derive(Clone, Copy, Debug)]
pub enum NavAction {
    Back,
    Forward,
    Reload,
}

impl NavAction {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "back" => Ok(Self::Back),
            "forward" => Ok(Self::Forward),
            "reload" => Ok(Self::Reload),
            _ => Err(format!("Unsupported navigation action: {raw}")),
        }
    }

    pub fn js(self) -> &'static str {
        match self {
            Self::Back => "window.history.back();",
            Self::Forward => "window.history.forward();",
            Self::Reload => "window.location.reload();",
        }
    }
}
