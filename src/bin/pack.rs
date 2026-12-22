use std::env;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();
    let (bin_dir, scripts_dir, output) = match args.len() {
        // pack <bin_dir> <output.zip>
        3 => (Path::new(&args[1]), None, &args[2]),
        // pack <bin_dir> <scripts_dir> <output.zip>
        4 => (Path::new(&args[1]), Some(Path::new(&args[2])), &args[3]),
        _ => {
            eprintln!("Usage: pack <bin_dir> [scripts_dir] <output.zip>");
            std::process::exit(1);
        }
    };

    if !bin_dir.is_dir() {
        return Err(format!("Binary directory not found: {}", bin_dir.display()).into());
    }

    let file = File::create(output)?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    // 1. All files from the binary directory (top level only)
    for entry in fs::read_dir(bin_dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_file() {
            let name = path.file_name().unwrap().to_str().unwrap();
            // Skip the pack binary itself and build artifacts
            if name.starts_with("pack")
                || path
                    .extension()
                    .is_some_and(|ext| ext == "d" || ext == "rlib")
            {
                continue;
            }
            zip.start_file(name, options)?;
            zip.write_all(&fs::read(&path)?)?;
            println!("Added binary: {}", name);
        }
    }

    // 2. Recursively add all files from the scripts directory (optional)
    if let Some(scripts_dir) = scripts_dir {
        if scripts_dir.is_dir() {
            add_dir_recursive(&mut zip, scripts_dir, "scripts", options)?;
        } else {
            println!(
                "Skipping scripts directory (not found): {}",
                scripts_dir.display()
            );
        }
    }

    zip.finish()?;
    println!("Created archive: {}", output);
    Ok(())
}

fn add_dir_recursive(
    zip: &mut ZipWriter<File>,
    dir: &Path,
    prefix: &str,
    options: SimpleFileOptions,
) -> Result<(), Box<dyn std::error::Error>> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let name = path.file_name().unwrap().to_string_lossy();
        let zip_name = if prefix.is_empty() {
            name.to_string()
        } else {
            format!("{}/{}", prefix, name)
        };

        if path.is_dir() {
            add_dir_recursive(zip, &path, &zip_name, options)?;
        } else {
            zip.start_file(&zip_name, options)?;
            zip.write_all(&fs::read(&path)?)?;
            println!("Added script: {}", zip_name);
        }
    }
    Ok(())
}
