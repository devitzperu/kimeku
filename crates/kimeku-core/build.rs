fn main() {
    // sqlx::migrate! incrusta las migraciones: recompilar cuando cambien.
    println!("cargo:rerun-if-changed=../../migrations");
}
