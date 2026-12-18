//! Legacy Microsoft Word DOC parser.
//!
//! Extracts text from Word 97-2003 binary documents (OLE compound files)
//! using the `unword` crate. RTF files carrying a `.doc` extension are
//! detected by signature and delegated to the RTF parser when available.

use std::path::Path;

use crate::error::{GlintIndexError, Result};

use super::trait_impl::{DocumentMetadata, DocumentParser, ParseResult};

/// OLE compound-file signature (`D0 CF 11 E0 A1 B1 1A E1`).
const OLE_MAGIC: &[u8] = &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

/// Parser for legacy Microsoft Word `.doc` documents.
pub struct DocParser;

impl DocParser {
    /// Creates a new `DocParser`.
    pub fn new() -> Self {
        Self
    }
}

impl Default for DocParser {
    fn default() -> Self {
        Self::new()
    }
}

/// Returns whether the bytes start with an RTF signature after whitespace.
fn looks_like_rtf(bytes: &[u8]) -> bool {
    bytes
        .iter()
        .skip_while(|byte| byte.is_ascii_whitespace())
        .take(5)
        .copied()
        .eq(b"{\\rtf".iter().copied())
}

impl DocumentParser for DocParser {
    fn supported_extensions(&self) -> &[&str] {
        &["doc"]
    }

    fn parse(&self, bytes: &[u8], path: &Path) -> Result<ParseResult> {
        if bytes.is_empty() {
            return Err(GlintIndexError::Other(format!(
                "empty legacy DOC file: {}",
                path.display()
            )));
        }

        if looks_like_rtf(bytes) {
            #[cfg(feature = "parser-rtf")]
            {
                return super::rtf::RtfParser::new().parse(bytes, path);
            }
            #[cfg(not(feature = "parser-rtf"))]
            {
                return Err(GlintIndexError::Other(format!(
                    "RTF content with .doc extension requires the parser-rtf feature: {}",
                    path.display()
                )));
            }
        }

        if !bytes.starts_with(OLE_MAGIC) {
            return Err(GlintIndexError::Other(format!(
                "not a legacy Word DOC (OLE) file: {}",
                path.display()
            )));
        }

        let document = unword::parse_doc(bytes).map_err(|err| {
            GlintIndexError::Other(format!(
                "legacy DOC extraction failed for {}: {}",
                path.display(),
                err
            ))
        })?;

        let mut parts = Vec::new();
        let body = document.body_text.trim();
        if !body.is_empty() {
            parts.push(body.to_string());
        }
        for textbox in document.textboxes {
            let text = textbox.trim();
            if !text.is_empty() && !parts.iter().any(|part| part == text) {
                parts.push(text.to_string());
            }
        }

        let content = parts.join("\n\n");
        if content.trim().is_empty() {
            return Err(GlintIndexError::Other(format!(
                "legacy DOC contains no extractable text: {}",
                path.display()
            )));
        }

        Ok(ParseResult {
            content,
            metadata: DocumentMetadata::default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_DOC: &[u8] = include_bytes!("../../tests/fixtures/sample.doc");

    #[test]
    fn supported_extensions() {
        let parser = DocParser::new();
        assert_eq!(parser.supported_extensions(), &["doc"]);
    }

    #[test]
    fn can_parse_doc_only() {
        let parser = DocParser::new();
        assert!(parser.can_parse(Path::new("document.doc")));
        assert!(!parser.can_parse(Path::new("document.docx")));
        assert!(!parser.can_parse(Path::new("document.pdf")));
    }

    #[test]
    fn parses_legacy_doc_text() {
        let parser = DocParser::new();
        let result = parser
            .parse(SAMPLE_DOC, Path::new("sample.doc"))
            .expect("sample fixture parses");

        assert!(result.content.contains("Quarterly Report"));
        assert!(result.content.contains("needle sentence"));
        assert!(result.content.contains("Revenue"));
        assert!(result.content.contains("Final paragraph"));
    }

    #[test]
    fn rejects_plain_text_with_doc_extension() {
        let parser = DocParser::new();
        let err = parser
            .parse(b"just plain text", Path::new("fake.doc"))
            .unwrap_err();
        assert!(err.to_string().contains("not a legacy Word DOC"));
    }

    #[test]
    fn rejects_empty_and_truncated_documents() {
        let parser = DocParser::new();
        assert!(parser.parse(b"", Path::new("empty.doc")).is_err());
        assert!(
            parser
                .parse(&SAMPLE_DOC[..1024], Path::new("truncated.doc"))
                .is_err()
        );
    }

    #[cfg(feature = "parser-rtf")]
    #[test]
    fn delegates_rtf_disguised_as_doc() {
        let parser = DocParser::new();
        let rtf = br"{\rtf1\ansi Disguised RTF content}";
        let result = parser.parse(rtf, Path::new("disguised.doc")).unwrap();
        assert!(result.content.contains("Disguised RTF content"));
    }
}
