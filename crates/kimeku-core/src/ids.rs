//! Identificadores. Filas nuevas: UUIDv7 en texto (ordenables por tiempo).
//! Las filas migradas desde la v0 conservan su cuid.

pub fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}
