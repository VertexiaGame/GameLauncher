mod uri;

use std::path::Path;

use tauri::Url;

use crate::game_build::LEGACY_STUDIO;

pub fn edit_argument(url: &Url, executable: &Path) -> Option<String> {
    let api_base = std::env::var("VERTIGO_API_DOMAIN").unwrap_or_default();
    let api_base = api_base.trim().trim_end_matches('/');
    let game_id = uri::parse_edit_uri(
        url,
        if api_base.is_empty() {
            "https://vertexia.xyz"
        } else {
            api_base
        },
    )?;
    if executable.file_name()? == LEGACY_STUDIO {
        return Some(url.to_string());
    }
    Some(format!("--edit-game={game_id}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{game_build::STUDIO, release::Result};

    #[test]
    fn forwards_the_edit_to_current_and_legacy_builds() -> Result<()> {
        let url = Url::parse("vertexia-studio://edit?game=17")?;
        assert_eq!(
            edit_argument(&url, Path::new(STUDIO)).as_deref(),
            Some("--edit-game=17")
        );
        assert_eq!(
            edit_argument(&url, Path::new(LEGACY_STUDIO)).as_deref(),
            Some(url.as_str())
        );
        Ok(())
    }
}
