use tauri::Url;

pub(super) fn parse_edit_uri(url: &Url, api_base: &str) -> Option<i32> {
    if url.scheme() != "vertexia-studio"
        || !url.host_str()?.eq_ignore_ascii_case("edit")
        || !matches!(url.path(), "" | "/")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return None;
    }

    let trusted = Url::parse(api_base).ok()?;
    let mut game_id = None;
    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "game" | "game_id" => {
                if game_id.is_some() {
                    return None;
                }
                let id = value.parse::<i32>().ok()?;
                if id <= 0 {
                    return None;
                }
                game_id = Some(id);
            }
            "base" | "api" => {
                let origin = Url::parse(&value).ok()?;
                if origin.origin() != trusted.origin()
                    || !origin.username().is_empty()
                    || origin.password().is_some()
                    || origin.path() != "/"
                    || origin.query().is_some()
                    || origin.fragment().is_some()
                {
                    return None;
                }
            }
            _ => {}
        }
    }
    game_id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_website_edit_link_and_configured_development_origin() {
        assert_eq!(
            parse_edit_uri(
                &Url::parse("vertexia-studio://edit?game=17&base=https%3A%2F%2Fvertexia.xyz")
                    .unwrap(),
                "https://vertexia.xyz",
            ),
            Some(17),
        );
        assert_eq!(
            parse_edit_uri(
                &Url::parse("vertexia-studio://edit?game=23&base=http%3A%2F%2F127.0.0.1%3A3000")
                    .unwrap(),
                "http://127.0.0.1:3000",
            ),
            Some(23),
        );
    }

    #[test]
    fn rejects_other_actions_origins_and_ambiguous_ids() {
        for uri in [
            "vertexia-studio://auth?game=17",
            "vertexia-studio://edit?game=0",
            "vertexia-studio://edit?game=17&game_id=42",
            "vertexia-studio://edit?game=17&base=https%3A%2F%2Fexample.test",
            "vertexia-studio://edit?game=17&base=http%3A%2F%2Fvertexia.xyz",
        ] {
            assert_eq!(
                parse_edit_uri(&Url::parse(uri).unwrap(), "https://vertexia.xyz"),
                None,
                "{uri}"
            );
        }
    }
}
