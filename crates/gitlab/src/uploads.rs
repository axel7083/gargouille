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
/// when it is one of the instance's at `site` (its scheme, host and the path GitLab is served
/// under, `https://gitlab.example.com/gitlab`); `None` otherwise. The caller checks `url` is on
/// the connection's host ([`gargouille_source::http::on_host`]).
pub(crate) fn api_path(url: &str, site: &str) -> Option<String> {
    let rest = url.strip_prefix(site)?;
    // No query nor fragment in an upload's path.
    let path = rest.split(['?', '#']).next()?;
    let path = path.strip_prefix('/')?;
    let (project, upload) = path.split_once("/uploads/")?;
    let (secret, name) = upload.split_once('/')?;
    let plain = |part: &str| !part.is_empty() && !part.contains(['/', '\\']) && part != "." && part != "..";
    if !plain(secret) || !secret.bytes().all(|byte| byte.is_ascii_alphanumeric()) || !plain(name) {
        return None;
    }
    let project = match project.strip_prefix("-/project/") {
        Some(id) if !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()) => id.to_owned(),
        Some(_) => return None,
        None => {
            let parts: Vec<&str> = project.split('/').collect();
            if parts.len() < 2 || parts.iter().any(|part| !plain(part) || part.starts_with('-')) {
                return None;
            }
            crate::project_id(project)
        }
    };
    Some(format!("/projects/{project}/uploads/{secret}/{name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SITE: &str = "https://gitlab.example.com";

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
                SITE
            )
            .as_deref(),
            Some("/projects/acme%2Fsub%2Fapp/uploads/0123abcd/shot.png")
        );
        assert_eq!(
            api_path(
                "https://gitlab.example.com/-/project/42/uploads/0123abcd/shot.png?x=1",
                SITE
            )
            .as_deref(),
            Some("/projects/42/uploads/0123abcd/shot.png")
        );
        assert_eq!(
            api_path(
                "https://gitlab.example.com/gitlab/acme/app/uploads/0123abcd/shot.png",
                "https://gitlab.example.com/gitlab"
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
        ] {
            assert_eq!(api_path(url, SITE), None, "{url}");
        }
    }
}
