use crate::error::ThemeError;

/// Largest font file a theme may bring.
pub const FONT_MAX_BYTES: usize = 3 * 1024 * 1024;

/// Check size and file signature of a user-supplied font (TTF, OTF, TTC or WOFF2).
/// This does not parse the font. Clients still decode it off the main thread
/// and fall back to the default font if their text engine rejects it.
pub fn validate_font_bytes(bytes: &[u8]) -> Result<(), ThemeError> {
    if bytes.len() > FONT_MAX_BYTES {
        return Err(ThemeError::FontTooLarge {
            size: bytes.len(),
            limit: FONT_MAX_BYTES,
        });
    }
    let magic: Option<&[u8]> = bytes.get(..4);
    let known = matches!(
        magic,
        Some([0x00, 0x01, 0x00, 0x00])
            | Some(b"OTTO")
            | Some(b"true")
            | Some(b"ttcf")
            | Some(b"wOF2")
    );
    if known {
        Ok(())
    } else {
        Err(ThemeError::BadFontFormat)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_known_signatures() {
        for magic in [&[0u8, 1, 0, 0][..], b"OTTO", b"wOF2", b"ttcf"] {
            let mut data = magic.to_vec();
            data.extend_from_slice(&[0; 32]);
            assert!(validate_font_bytes(&data).is_ok());
        }
    }

    #[test]
    fn rejects_other_files_and_huge_ones() {
        assert_eq!(validate_font_bytes(b"<svg"), Err(ThemeError::BadFontFormat));
        assert_eq!(validate_font_bytes(b""), Err(ThemeError::BadFontFormat));
        let big = vec![0u8; FONT_MAX_BYTES + 1];
        assert!(matches!(
            validate_font_bytes(&big),
            Err(ThemeError::FontTooLarge { .. })
        ));
    }
}
