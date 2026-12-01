//! Types shared by every Kokofeed crate and client.

/// The product name shown to people. Rename the project by changing
/// `brand.json` and running `scripts/rename.py`; a test keeps this in sync.
pub const APP_NAME: &str = "Kokofeed";

/// Lowercase form used in package names, file names and URL schemes.
pub const APP_SLUG: &str = "kokofeed";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constants_match_brand_file() {
        let raw = include_str!("../../brand.json");
        let name_ok = raw.contains(&format!("\"name\": \"{APP_NAME}\""));
        let slug_ok = raw.contains(&format!("\"slug\": \"{APP_SLUG}\""));
        assert!(name_ok && slug_ok, "brand.json and the constants disagree");
    }
}
