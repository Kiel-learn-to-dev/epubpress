use epubpress_core::ThemeId;

const BASE_CSS: &str = include_str!("../../../app/assets/themes/base.css");
const VINTAGE_CSS: &str = include_str!("../../../app/assets/themes/vintage.css");
const EDITORIAL_CSS: &str = include_str!("../../../app/assets/themes/editorial_nyt.css");
const ACADEMIC_CSS: &str = include_str!("../../../app/assets/themes/academic.css");

const DROP_CAP_CSS: &str = r#"
h1 + p::first-letter {
    float: left;
    font-family: "EpubHeading", serif;
    font-size: 3.1em;
    line-height: 0.85;
    padding-right: 0.12em;
    padding-top: 0.05em;
}
"#;

pub fn build_stylesheet(theme: ThemeId, enable_drop_cap: bool, font_faces_css: &str) -> String {
    let theme_extra = match theme {
        ThemeId::Vintage => VINTAGE_CSS,
        ThemeId::EditorialNyt => EDITORIAL_CSS,
        ThemeId::Academic => ACADEMIC_CSS,
    };
    let drop_cap = if enable_drop_cap && matches!(theme, ThemeId::Vintage) {
        DROP_CAP_CSS
    } else {
        ""
    };
    format!("{font_faces_css}\n{BASE_CSS}\n{theme_extra}\n{drop_cap}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_css_enforces_kindle_rules() {
        for theme in [ThemeId::Vintage, ThemeId::EditorialNyt, ThemeId::Academic] {
            let css = build_stylesheet(theme, true, "");
            assert!(css.contains("line-height: 1.45"));
            assert!(css.contains("margin: 0 2%"));
            assert!(!css.contains("font-size: 16px"));
            assert!(!css.contains("background-color:"));
        }
    }
}
