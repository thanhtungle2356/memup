use anyhow::{bail, Result};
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
    llm::router::LlmRouter,
    models::WordSource,
    seed::patterns::seed_patterns,
    services::labeling::run_cli_labeling,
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
        /// Optional expected total words per level (useful when JSON omits `counts.total`)
        #[arg(long)]
        expected_total: Option<usize>,
        /// Parse and print report without writing to MongoDB
        #[arg(long)]
        dry_run: bool,
    },

    /// Bulk-label unlabeled words with CEFR, tracks, and topics using LLM
    Label {
        /// Maximum number of words to process in this run
        #[arg(long, default_value_t = 1000)]
        limit: usize,
        /// Optional source filter: prepedu | memrise
        #[arg(long)]
        source: Option<String>,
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
            let report = seed_patterns(&database).await?;
            println!(
                "Seeded {} intents, {} patterns, and {} seed sentences.",
                report.intents, report.patterns, report.sentences
            );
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
        Commands::ImportMemrise {
            dir,
            expected_total,
            dry_run,
        } => {
            let loaded = load_memrise_dir(&dir, expected_total)?;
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
        Commands::Label { limit, source } => {
            let source_filter = match source {
                Some(ref s) => match WordSource::parse(s) {
                    Some(parsed) => Some(parsed),
                    None => bail!("invalid --source '{s}'; expected prepedu or memrise"),
                },
                None => None,
            };
            let cfg = AppConfig::from_env_cli(true)?;
            let database = db::connect(&cfg).await?;
            db::ensure_indexes(&database).await?;
            let llm = LlmRouter::from_config(&cfg)?;
            let report = run_cli_labeling(&database, &llm, limit, source_filter, 5).await?;
            println!(
                "Labeling finished: requested={} labeled={} skipped={} remaining={} rate_limited={}",
                report.requested,
                report.labeled,
                report.skipped,
                report.remaining,
                report.rate_limited
            );
        }
    }
    Ok(())
}
