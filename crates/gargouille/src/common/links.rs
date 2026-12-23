//! What a click may open.

use gpui_kit::SharedString;

/// `url` when it is a web page ([`gargouille_model::is_web_url`]): the only links a click may
/// open.
pub(crate) fn web_url(url: &str) -> Option<SharedString> {
    gargouille_model::is_web_url(url).then(|| SharedString::from(url.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_links_open() {
        for url in [
            "https://github.com/acme/widget/actions/runs/1",
            "http://ci.example.com/job/7",
            "HTTPS://Example.com",
        ] {
            assert_eq!(web_url(url).as_deref(), Some(url), "{url}");
        }
        for url in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "ftp://example.com/log",
            "vscode://open?file=x",
            "https:",
            "https://",
            " https://example.com",
            "",
        ] {
            assert_eq!(web_url(url), None, "{url:?}");
        }
    }
}
