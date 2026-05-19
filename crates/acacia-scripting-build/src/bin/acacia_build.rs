use std::path::PathBuf;

use clap::{Parser, Subcommand};

use acacia_scripting_build::{NativeAotBuilder, WasmAotBuilder, WasmBundler};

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

    /// Compile a .NET project to a WASM AOT module.
    WasmAot {
        /// Path to the .csproj file.
        #[arg(long)]
        project: PathBuf,

        /// Output directory for the WASM artifacts.
        #[arg(long, default_value = "bin/wasm-aot")]
        output: PathBuf,

        /// Build configuration (e.g. Release, Debug).
        #[arg(long, default_value = "Release")]
        configuration: String,
    },

    /// Bundle the Rust engine WASM and C# scripts WASM into a web-ready package.
    WasmBundle {
        /// Path to the compiled engine .wasm file.
        #[arg(long)]
        engine_wasm: PathBuf,

        /// Path to the C# scripts .csproj file.
        #[arg(long)]
        scripts_project: PathBuf,

        /// Output directory for the bundle.
        #[arg(long, default_value = "bin/web")]
        output: PathBuf,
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
            let mut builder = NativeAotBuilder::new(project)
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

        Commands::WasmAot {
            project,
            output,
            configuration,
        } => {
            let builder = WasmAotBuilder::new(project)
                .output_dir(output)
                .configuration(configuration);
            match builder.build() {
                Ok(path) => println!("WASM AOT build succeeded: {}", path.display()),
                Err(e) => {
                    eprintln!("WASM AOT build failed: {e}");
                    std::process::exit(1);
                }
            }
        }

        Commands::WasmBundle {
            engine_wasm,
            scripts_project,
            output,
        } => {
            let bundler = WasmBundler::new(engine_wasm, scripts_project, output);
            match bundler.bundle() {
                Ok(artifacts) => {
                    println!("WASM bundle succeeded:");
                    println!("  engine wasm : {}", artifacts.engine_wasm.display());
                    println!("  scripts wasm: {}", artifacts.scripts_wasm.display());
                    println!("  loader js   : {}", artifacts.loader_js.display());
                    println!("  index html  : {}", artifacts.index_html.display());
                }
                Err(e) => {
                    eprintln!("WASM bundle failed: {e}");
                    std::process::exit(1);
                }
            }
        }
    }
}
