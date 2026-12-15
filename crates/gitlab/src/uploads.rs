//! The files users attach in GitLab (an image dropped in a description or a comment): their
//! URLs, and how they are read with the connection's token.
//!
//! GitLab writes them as links relative to the project (`/uploads/<secret>/<name>`), or, in
//! newer instances' rendered text, as `/-/project/<id>/uploads/<secret>/<name>`. The text read is
//! made absolute ([`absolute`]), and an upload of the connection's own instance is read through
//! its API (`GET /projects/:id/uploads/:secret/:filename`, GitLab 17.4 and later): the web route
//! takes no token.

/// `text` (a description, a comment, as written) with its uploads, written relative to the
/// project, absolute: on `site` (`https://gitlab.example.com`, with the path GitLab is served
/// under), in project `project` (`group/app`). A Markdown link or image (`](/uploads/…`) and an
/// HTML attribute (`src="/uploads/…"`) are; other text is left as is.
pub(crate) fn absolute(text: &str, site: &str, project: &str) -> String {
    if !text.contains("/uploads/") {
        return text.to_owned();
    }
    let base = format!("{site}/{project}/uploads/");
    let mut text = text.to_owned();
    for before in ["](", "src=\"", "src='", "href=\"", "href='"] {
        text = text.replace(&format!("{before}/uploads/"), &format!("{before}{base}"));
    }
    text
}

/// The API path that reads the upload at `url` (`/projects/group%2Fapp/uploads/<secret>/<name>`),
/// when it is one of the instance's on `host`, GitLab served under `root` (`/gitlab`, or empty):
/// over HTTPS on that host only, its path read once its dot segments are resolved, nothing hidden
/// in it ([`gargouille_source::http::path_on_host`]). `None` otherwise.
pub(crate) fn api_path(url: &str, host: &str, root: &str) -> Option<String> {
    let (_, segments) = gargouille_source::http::path_on_host(url, host)?;
    let root: Vec<&str> = root.split('/').filter(|part| !part.is_empty()).collect();
    if segments.len() < root.len() || segments.iter().zip(&root).any(|(segment, part)| segment != part) {
        return None;
    }
    let path = &segments[root.len()..];
    // `<project…>/uploads/<secret>/<name>`, the secret letters and digits.
    let [project @ .., uploads, secret, name] = path else {
        return None;
    };
    if uploads != "uploads" || secret.is_empty() || !secret.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return None;
    }
    let project = match project {
        [dash, kind, id] if dash == "-" && kind == "project" && id.bytes().all(|byte| byte.is_ascii_digit()) => {
            id.clone()
        }
        [_, _, ..] if project.iter().all(|part| !part.starts_with('-')) => crate::project_id(&project.join("/")),
        _ => return None,
    };
    Some(format!("/projects/{project}/uploads/{secret}/{name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SITE: &str = "https://gitlab.example.com";
    const HOST: &str = "gitlab.example.com";

    #[test]
    fn an_upload_relative_to_the_project_is_made_absolute() {
        let text = "See ![shot](/uploads/0123abcd/shot.png) and <img src=\"/uploads/89ef/a.png\" width=\"300\">, \
                    not `/uploads/` in code words or https://elsewhere.example/uploads/x.png.";
        assert_eq!(
            absolute(text, SITE, "acme/app"),
            "See ![shot](https://gitlab.example.com/acme/app/uploads/0123abcd/shot.png) and \
             <img src=\"https://gitlab.example.com/acme/app/uploads/89ef/a.png\" width=\"300\">, \
             not `/uploads/` in code words or https://elsewhere.example/uploads/x.png."
        );
    }

    #[test]
    fn an_upload_is_read_through_the_api() {
        assert_eq!(
            api_path(
                "https://gitlab.example.com/acme/sub/app/uploads/0123abcd/shot.png",
                HOST,
                ""
            )
            .as_deref(),
            Some("/projects/acme%2Fsub%2Fapp/uploads/0123abcd/shot.png")
        );
        assert_eq!(
            api_path(
                "https://gitlab.example.com/-/project/42/uploads/0123abcd/shot.png?x=1",
                HOST,
                ""
            )
            .as_deref(),
            Some("/projects/42/uploads/0123abcd/shot.png")
        );
        assert_eq!(
            api_path(
                "https://gitlab.example.com/gitlab/acme/app/uploads/0123abcd/shot.png",
                HOST,
                "/gitlab"
            )
            .as_deref(),
            Some("/projects/acme%2Fapp/uploads/0123abcd/shot.png"),
            "under the path GitLab is served at"
        );
    }

    #[test]
    fn what_is_no_upload_is_none() {
        for url in [
            // A person's picture.
            "https://gitlab.example.com/uploads/-/system/user/avatar/7/avatar.png",
            // Another host.
            "https://gitlab.example.com.evil.example/acme/app/uploads/0123abcd/shot.png",
            // Odd parts.
            "https://gitlab.example.com/acme/app/uploads/0123abcd/../../x",
            "https://gitlab.example.com/acme/app/uploads/01-23/shot.png",
            "https://gitlab.example.com/acme/app/uploads/0123abcd/",
            "https://gitlab.example.com/-/project/x/uploads/0123abcd/shot.png",
            "https://gitlab.example.com/app/uploads/0123abcd/shot.png",
            "https://gitlab.example.com/acme/app/-/raw/main/shot.png",
            // Hidden dots: `%2e%2e` resolves to `..`, an encoded separator stays refused.
            "https://gitlab.example.com/acme/app/uploads/0123abcd/%2e%2e",
            "https://gitlab.example.com/acme/app/uploads/0123abcd/a%2f..%2fb",
            "http://gitlab.example.com/acme/app/uploads/0123abcd/shot.png",
        ] {
            assert_eq!(api_path(url, HOST, ""), None, "{url}");
        }
    }
}
