use anyhow::Result;
use clap::{Parser, Subcommand};
use memup_core::{
    config::AppConfig,
    db,
    importers::{
        memrise::{import_memrise_loaded, load_memrise_dir},
        prepedu::{
            fetch_prepedu_html, import_prepedu_rows, parse_prepedu_html, DEFAULT_PREPEDU_URL,
        },
    },
    seed::patterns::seed_patterns,
};
use std::path::PathBuf;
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

    /// Import 1000 common English words from PREP blog HTML
    ImportPrepedu {
        /// Source URL to fetch HTML from
        #[arg(long, default_value = DEFAULT_PREPEDU_URL)]
        url: String,
        /// Local saved HTML file (overrides --url)
        #[arg(long)]
        file: Option<PathBuf>,
        /// Parse and print report without writing to MongoDB
        #[arg(long)]
        dry_run: bool,
    },

    /// Import Memrise progress JSON dumps from a local directory
    ImportMemrise {
        /// Directory containing <cefr>-<nn>.json files
        #[arg(long, default_value = "dumps/memrise")]
        dir: PathBuf,
        /// Parse and print report without writing to MongoDB
        #[arg(long)]
        dry_run: bool,
    },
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
        Commands::ImportPrepedu { url, file, dry_run } => {
            let html = match file {
                Some(path) => std::fs::read_to_string(path)?,
                None => fetch_prepedu_html(&url).await?,
            };
            let rows = parse_prepedu_html(&html);
            if dry_run {
                let skipped = rows
                    .iter()
                    .filter(|r| r.status == memup_core::models::WordStatus::Skip)
                    .count();
                println!(
                    "[dry-run] PREP parsed={} queued={} skip(stopwords)={}",
                    rows.len(),
                    rows.len() - skipped,
                    skipped
                );
                return Ok(());
            }
            let cfg = AppConfig::from_env_cli(false)?;
            let database = db::connect(&cfg).await?;
            db::ensure_indexes(&database).await?;
            let report = import_prepedu_rows(&database, &rows, false).await?;
            println!(
                "PREP import complete: total={} inserted={} already_exists={} skip={}",
                report.total_rows, report.inserted, report.already_exists, report.skipped_stopwords
            );
        }
        Commands::ImportMemrise { dir, dry_run } => {
            let loaded = load_memrise_dir(&dir)?;
            let report = if dry_run {
                import_memrise_loaded(None, &loaded, true).await?
            } else {
                let cfg = AppConfig::from_env_cli(false)?;
                let database = db::connect(&cfg).await?;
                db::ensure_indexes(&database).await?;
                import_memrise_loaded(Some(&database), &loaded, false).await?
            };

            for skipped in &report.skipped_files {
                println!("WARN: skipped unrecognized file: {skipped}");
            }
            for lvl in &report.levels {
                println!(
                    "{}: total={} new={} merged={} known={} skip={}",
                    lvl.cefr,
                    lvl.total_entries,
                    lvl.inserted,
                    lvl.merged,
                    lvl.known,
                    lvl.skipped_stopwords
                );
                for w in &lvl.warnings {
                    println!("  WARN: {w}");
                }
            }
        }
    }
    Ok(())
}
