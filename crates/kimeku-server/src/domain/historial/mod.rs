//! Utilidades compartidas por bitácora e historial: línea de tiempo (`activity_log`)
//! y formato de fechas.

/// Expresión SQL que formatea una columna `timestamptz` como RFC 3339 en UTC.
/// (sqlx no decodifica `jiff`; las fechas se exponen como texto.)
macro_rules! ts {
    ($col:literal) => {
        concat!(
            "to_char(",
            $col,
            " AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"')"
        )
    };
}
pub(crate) use ts;

pub mod timeline;
