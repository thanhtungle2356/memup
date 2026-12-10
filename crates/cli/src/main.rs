use anyhow::Result;
use clap::{Parser, Subcommand};
use memup_core::{config::AppConfig, db, seed::patterns::seed_patterns};
use tracing_subscriber::{fmt, EnvFilter};

#[derive(Debug, Parser)]
#[command(name = "memup-cli", about = "CLI tools for memup (English Daily)")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Upsert the 12 default sentence patterns into MongoDB
    SeedPatterns,
}

#[tokio::main]
async fn main() -> Result<()> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    fmt().with_env_filter(filter).init();

    let cli = Cli::parse();
    match cli.command {
        Commands::SeedPatterns => {
            let cfg = AppConfig::from_env_cli(false)?;
            let database = db::connect(&cfg).await?;
            db::ensure_indexes(&database).await?;
            let count = seed_patterns(&database).await?;
            println!("Seeded {count} patterns.");
        }
    }
    Ok(())
}
