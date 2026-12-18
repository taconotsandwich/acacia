use std::path::PathBuf;

use clap::{Parser, Subcommand};

use acacia_scripting_build::NativeAotBuilder;

#[derive(Parser)]
#[command(name = "acacia-build", about = "Acacia scripting build tool")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Compile a .NET project to a NativeAOT shared library.
    NativeAot {
        /// Path to the .csproj file.
        #[arg(long)]
        project: PathBuf,

        /// Output directory for the compiled library.
        #[arg(long, default_value = "bin/nativeaot")]
        output: PathBuf,

        /// Build configuration (e.g. Release, Debug).
        #[arg(long, default_value = "Release")]
        configuration: String,

        /// Runtime identifier (e.g. osx-arm64, linux-x64). Auto-detected if omitted.
        #[arg(long)]
        rid: Option<String>,
    },
}

fn main() {
    let cli = Cli::parse();

    match cli.command {
        Commands::NativeAot {
            project,
            output,
            configuration,
            rid,
        } => {
            let engine = acacia_paths::engine_source_root();
            let engine_output_root = acacia_paths::engine_output_root(&engine).unwrap_or_else(|error| {
                eprintln!("{error}");
                std::process::exit(1);
            });
            let mut builder = NativeAotBuilder::new(project, &engine_output_root, "")
                .output_dir(output)
                .configuration(configuration);
            if let Some(rid) = rid {
                builder = builder.runtime_identifier(rid);
            }
            match builder.build() {
                Ok(path) => println!("NativeAOT build succeeded: {}", path.display()),
                Err(e) => {
                    eprintln!("NativeAOT build failed: {e}");
                    std::process::exit(1);
                }
            }
        }
    }
}
