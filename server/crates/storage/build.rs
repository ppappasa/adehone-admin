// `sqlx::migrate!` embeds files at compile time; without this, adding a migration does not
// recompile the crate and the new schema is silently missing from the binary.
fn main() {
    println!("cargo:rerun-if-changed=migrations");
}
