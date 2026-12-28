//! Detección del tipo real de un archivo por su contenido.
//!
//! El `Content-Type` que manda el navegador se ignora. Lista permitida:
//! png, jpeg, webp, gif, pdf, zip (por firma binaria con `infer`), svg (XML cuya raíz
//! es `<svg`) y texto UTF-8 sin bytes NUL (txt, md, csv, json, sql, según la extensión).

/// Tipo detectado de un archivo permitido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileType {
    Png,
    Jpeg,
    Webp,
    Gif,
    Pdf,
    Zip,
    Svg,
    Text,
    Markdown,
    Csv,
    Json,
    Sql,
}

impl FileType {
    pub fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
            Self::Gif => "image/gif",
            Self::Pdf => "application/pdf",
            Self::Zip => "application/zip",
            Self::Svg => "image/svg+xml",
            Self::Text => "text/plain",
            Self::Markdown => "text/markdown",
            Self::Csv => "text/csv",
            Self::Json => "application/json",
            Self::Sql => "application/sql",
        }
    }

    pub fn from_mime(m: &str) -> Option<Self> {
        Some(match m {
            "image/png" => Self::Png,
            "image/jpeg" => Self::Jpeg,
            "image/webp" => Self::Webp,
            "image/gif" => Self::Gif,
            "application/pdf" => Self::Pdf,
            "application/zip" => Self::Zip,
            "image/svg+xml" => Self::Svg,
            "text/plain" => Self::Text,
            "text/markdown" => Self::Markdown,
            "text/csv" => Self::Csv,
            "application/json" => Self::Json,
            "application/sql" => Self::Sql,
            _ => return None,
        })
    }

    /// Puede mostrarse en línea (imágenes rasterizadas y PDF). Todo lo demás —SVG
    /// incluido— se sirve siempre como descarga.
    pub fn inline_safe(self) -> bool {
        matches!(
            self,
            Self::Png | Self::Jpeg | Self::Webp | Self::Gif | Self::Pdf
        )
    }

    /// `Content-Type` con el que se sirve (los textos con charset explícito).
    pub fn content_type(self) -> &'static str {
        match self {
            Self::Text => "text/plain; charset=utf-8",
            Self::Markdown => "text/markdown; charset=utf-8",
            Self::Csv => "text/csv; charset=utf-8",
            Self::Json => "application/json; charset=utf-8",
            Self::Sql => "application/sql; charset=utf-8",
            other => other.mime(),
        }
    }
}

/// Bytes iniciales que se examinan para la firma binaria y la raíz SVG.
pub const HEAD_LEN: usize = 8 * 1024;

/// Validador incremental de "texto": UTF-8 válido y sin bytes NUL.
#[derive(Debug, Default)]
pub struct TextSniffer {
    carry: Vec<u8>,
    invalid: bool,
}

impl TextSniffer {
    pub fn feed(&mut self, chunk: &[u8]) {
        if self.invalid {
            return;
        }
        if chunk.contains(&0) {
            self.invalid = true;
            return;
        }
        let mut buf = std::mem::take(&mut self.carry);
        buf.extend_from_slice(chunk);
        match std::str::from_utf8(&buf) {
            Ok(_) => {}
            Err(e) => match e.error_len() {
                // Secuencia incompleta al final del bloque: se completa con el siguiente.
                None if buf.len() - e.valid_up_to() < 4 => {
                    self.carry = buf[e.valid_up_to()..].to_vec();
                }
                _ => self.invalid = true,
            },
        }
    }

    /// `true` si todo lo recibido es texto válido.
    pub fn finish(self) -> bool {
        !self.invalid && self.carry.is_empty()
    }
}

/// ¿El documento es un SVG? (XML cuya raíz es `<svg`). Admite BOM, declaración XML,
/// comentarios, instrucciones de procesamiento y DOCTYPE antes de la raíz.
pub fn is_svg(head: &[u8]) -> bool {
    let s = match std::str::from_utf8(head) {
        Ok(s) => s,
        // Cabecera cortada a mitad de un carácter: se usa la parte válida.
        Err(e) => match std::str::from_utf8(&head[..e.valid_up_to()]) {
            Ok(s) => s,
            Err(_) => return false,
        },
    };
    let mut rest = s.strip_prefix('\u{feff}').unwrap_or(s);
    loop {
        rest = rest.trim_start();
        if let Some(r) = rest.strip_prefix("<?") {
            match r.find("?>") {
                Some(i) => rest = &r[i + 2..],
                None => return false,
            }
        } else if let Some(r) = rest.strip_prefix("<!--") {
            match r.find("-->") {
                Some(i) => rest = &r[i + 3..],
                None => return false,
            }
        } else if rest.len() >= 9 && rest[..9].eq_ignore_ascii_case("<!DOCTYPE") {
            let r = &rest[9..];
            let gt = r.find('>');
            let br = r.find('[');
            let end = match (br, gt) {
                // Subconjunto interno: termina en "]>".
                (Some(b), Some(g)) if b < g => r[b..].find("]>").map(|i| b + i + 2),
                (_, Some(g)) => Some(g + 1),
                _ => None,
            };
            match end {
                Some(i) => rest = &r[i..],
                None => return false,
            }
        } else {
            break;
        }
    }
    let Some(r) = rest.strip_prefix("<svg") else {
        return false;
    };
    matches!(
        r.chars().next(),
        Some(c) if c.is_ascii_whitespace() || c == '>' || c == '/'
    )
}

/// Resultado de la detección.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detection {
    Allowed(FileType),
    NotAllowed,
}

/// Decide el tipo a partir de la cabecera, de si todo el contenido es texto y de la
/// extensión del nombre original (solo para distinguir entre formatos de texto).
pub fn detect(head: &[u8], is_text: bool, original_name: &str) -> Detection {
    if head.is_empty() {
        return Detection::NotAllowed;
    }
    if is_text && is_svg(head) {
        return Detection::Allowed(FileType::Svg);
    }
    if let Some(kind) = infer::get(head) {
        return match kind.mime_type() {
            "image/png" => Detection::Allowed(FileType::Png),
            "image/jpeg" => Detection::Allowed(FileType::Jpeg),
            "image/webp" => Detection::Allowed(FileType::Webp),
            "image/gif" => Detection::Allowed(FileType::Gif),
            "application/pdf" => Detection::Allowed(FileType::Pdf),
            "application/zip" => Detection::Allowed(FileType::Zip),
            // HTML, XML no SVG, ejecutables, documentos de Office, etc.
            _ => Detection::NotAllowed,
        };
    }
    if !is_text {
        return Detection::NotAllowed;
    }
    let ext = original_name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase());
    match ext.as_deref() {
        None | Some("txt") | Some("text") | Some("log") => Detection::Allowed(FileType::Text),
        Some("md") | Some("markdown") => Detection::Allowed(FileType::Markdown),
        Some("csv") => Detection::Allowed(FileType::Csv),
        Some("json") => Detection::Allowed(FileType::Json),
        Some("sql") => Detection::Allowed(FileType::Sql),
        _ => Detection::NotAllowed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = &[
        0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D,
    ];

    #[test]
    fn binary_signatures() {
        assert_eq!(
            detect(PNG, false, "x.txt"),
            Detection::Allowed(FileType::Png)
        );
        assert_eq!(
            detect(b"%PDF-1.7\n", true, "a.png"),
            Detection::Allowed(FileType::Pdf)
        );
        assert_eq!(
            detect(b"MZ\x90\x00\x03\x00", false, "a.png"),
            Detection::NotAllowed
        );
    }

    #[test]
    fn svg_by_content() {
        assert!(is_svg(b"<svg xmlns='http://www.w3.org/2000/svg'/>"));
        assert!(is_svg(
            b"\xef\xbb\xbf<?xml version=\"1.0\"?>\n<!-- c -->\n<!DOCTYPE svg PUBLIC \"x\" \"y\">\n<svg>"
        ));
        assert!(is_svg(b"<!DOCTYPE svg [ <!ENTITY a \"b\"> ]><svg>"));
        assert!(!is_svg(b"<svgx>"));
        assert!(!is_svg(b"<html><svg>"));
        assert_eq!(
            detect(b"<svg onload='x'>", true, "nota.txt"),
            Detection::Allowed(FileType::Svg)
        );
    }

    #[test]
    fn text_by_extension() {
        assert_eq!(
            detect(b"a,b\n1,2", true, "x.csv"),
            Detection::Allowed(FileType::Csv)
        );
        assert_eq!(
            detect(b"# hola", true, "x.MD"),
            Detection::Allowed(FileType::Markdown)
        );
        assert_eq!(
            detect(b"select 1", true, "x.sql"),
            Detection::Allowed(FileType::Sql)
        );
        assert_eq!(
            detect(b"hola", true, "LEEME"),
            Detection::Allowed(FileType::Text)
        );
        assert_eq!(detect(b"alert(1)", true, "x.js"), Detection::NotAllowed);
        assert_eq!(
            detect(b"<html><script>", true, "x.txt"),
            Detection::NotAllowed
        );
        assert_eq!(detect(b"hola", false, "x.txt"), Detection::NotAllowed);
        assert_eq!(detect(b"", true, "x.txt"), Detection::NotAllowed);
    }

    #[test]
    fn text_sniffer_handles_split_utf8_and_nul() {
        let s = "ñandú".as_bytes();
        let mut t = TextSniffer::default();
        t.feed(&s[..1]);
        t.feed(&s[1..]);
        assert!(t.finish());
        let mut t = TextSniffer::default();
        t.feed(b"ab\0c");
        assert!(!t.finish());
        let mut t = TextSniffer::default();
        t.feed(&[0xff, 0xfe]);
        assert!(!t.finish());
        let mut t = TextSniffer::default();
        t.feed(&s[..1]);
        assert!(!t.finish());
    }
}
