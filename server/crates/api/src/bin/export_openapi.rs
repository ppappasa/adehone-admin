use std::fs;
use std::path::PathBuf;

use anyhow::{bail, Context};
use synapse_lab_api::openapi::render_openapi_json;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let generated = render_openapi_json().context("failed to serialize OpenAPI spec")?;

    match args.as_slice() {
        [flag, path] if flag == "--check" => {
            let committed = fs::read_to_string(path)
                .with_context(|| format!("failed to read committed OpenAPI file at {path}"))?;
            if committed != generated {
                bail!(
                    "OpenAPI contract drift detected in {path}. Run `cargo run -p synapse-lab-api --bin export-openapi -- {path}` and review the diff."
                );
            }
            println!("OpenAPI contract OK: {path}");
            Ok(())
        }
        [path] => {
            let out_path = PathBuf::from(path);
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&out_path, generated)
                .with_context(|| format!("failed to write OpenAPI file to {path}"))?;
            println!("Wrote OpenAPI contract to {path}");
            Ok(())
        }
        _ => {
            bail!("Usage: export-openapi <output-path> | export-openapi --check <committed-path>");
        }
    }
}
