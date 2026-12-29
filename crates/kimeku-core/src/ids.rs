//! Identificadores: UUIDv7 en texto (ordenables por tiempo), el mismo formato que el
//! `DEFAULT uuidv7()` de las tablas.

pub fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}
