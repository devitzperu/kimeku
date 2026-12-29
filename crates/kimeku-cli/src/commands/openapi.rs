//! `kimeku openapi` (oculto): imprime la especificación OpenAPI sin base de datos.

pub fn run() -> anyhow::Result<()> {
    let spec = kimeku_server::openapi::spec();
    println!("{}", serde_json::to_string_pretty(&spec)?);
    Ok(())
}
