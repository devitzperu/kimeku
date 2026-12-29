//! Búsqueda global: fragmentos SQL de autorización (réplica en SQL de `kimeku_authz`).
//!
//! Los fragmentos solo interpolan alias y números de parámetro fijos del código, nunca
//! datos del usuario.

/// Condición SQL: el proceso `alias` es visible para un usuario interno.
/// Réplica de `kimeku_authz::process_visible_internal`: sin áreas, o ADMIN, o autor, o miembro
/// de alguna de sus áreas. Parámetros: `$uid` (text), `$admin` (bool), `$areas` (text[]).
/// Nunca devuelve NULL (se puede negar con `NOT`). No comprueba la organización: el llamador
/// filtra `alias.org_id`.
pub fn process_visible_internal_sql(alias: &str, uid: u8, admin: u8, areas: u8) -> String {
    format!(
        "(NOT EXISTS (SELECT 1 FROM process_areas pa WHERE pa.process_id = {alias}.id) \
          OR ${admin} \
          OR {alias}.created_by IS NOT DISTINCT FROM ${uid} \
          OR EXISTS (SELECT 1 FROM process_areas pa WHERE pa.process_id = {alias}.id AND pa.area_id = ANY(${areas})))"
    )
}

/// Convierte un fragmento de `ts_headline` con marcadores `\u{1}`/`\u{2}` en HTML seguro:
/// todo el texto se escapa y solo los marcadores pasan a `<mark>`/`</mark>`.
pub fn safe_snippet(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 16);
    for ch in raw.chars() {
        match ch {
            '\u{1}' => out.push_str("<mark>"),
            '\u{2}' => out.push_str("</mark>"),
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if c.is_control() && c != '\n' && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippet_is_escaped() {
        assert_eq!(
            safe_snippet("a <script>\u{1}x\u{2}</script> & \"q\""),
            "a &lt;script&gt;<mark>x</mark>&lt;/script&gt; &amp; &quot;q&quot;"
        );
    }
}
