use anyhow::Result;
use clap::{Parser, Subcommand};

mod analyze;
mod cache;
mod commands;
mod config;
mod debug;
mod discover;
mod exclude;
mod indexing;
mod merge;
mod metadata;
mod output;
mod paths;
mod project;
mod queries;
mod scip_tool;
mod scope;
mod session;
mod source;
mod sql;
mod symbols;
mod targets;

#[derive(Parser)]
#[command(name = "scip-cli", version = env!("CARGO_PKG_VERSION"), author = "Ariel Flesler")]
#[command(about = "Fast code intelligence via SCIP indexes")]
#[command(after_help = "AI agents: run 'scip-cli skill' for quick reference")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Find references to a symbol
    Refs {
        /// Symbol name(s)
        #[arg(required = true)]
        symbol: Vec<String>,
        /// Max reference lines (default: 10)
        #[arg(long, default_value = "10")]
        limit: usize,
        /// Limit results to a file or directory under the project root
        #[arg(long)]
        path: Option<String>,
        /// Print unique file paths only (one per line, for piping)
        #[arg(long)]
        paths_only: bool,
    },
    /// Find symbol definition
    Code {
        /// Symbol name(s)
        #[arg(required = true)]
        symbol: Vec<String>,
        /// Filter by kind
        #[arg(long)]
        kind: Option<String>,
        /// Max matching symbols (default: 10)
        #[arg(long, default_value = "10")]
        limit: usize,
        /// Limit results to a file or directory under the project root
        #[arg(long)]
        path: Option<String>,
        /// Max source lines per definition body (default: 80, use 0 for unlimited)
        #[arg(long)]
        max_lines: Option<usize>,
        /// Show full definition (equivalent to --max-lines 0)
        #[arg(long)]
        full: bool,
        /// Skip first N lines of definition (use with --max-lines for pagination)
        #[arg(long, default_value = "0")]
        offset: usize,
        /// Show only file, line range, and first line (not full body)
        #[arg(long)]
        snippet: bool,
        /// Prefix each line with its line number
        #[arg(short = 'n', long)]
        line_numbers: bool,
    },
    /// Search symbols by pattern
    Search {
        /// Search pattern(s), matched with OR logic
        #[arg(required = true)]
        pattern: Vec<String>,
        /// Filter by kind
        #[arg(long)]
        kind: Option<String>,
        /// Max results (default: 10)
        #[arg(long, default_value = "10")]
        limit: usize,
        /// Limit results to a file or directory under the project root
        #[arg(long)]
        path: Option<String>,
        /// Print symbol names only (one per line, for piping)
        #[arg(long)]
        names_only: bool,
        /// Print unique file paths only (one per line, for piping)
        #[arg(long)]
        paths_only: bool,
    },
    /// List symbols in a file
    /// List symbols in a file
    Symbols {
        /// File path or pattern
        file: String,
        /// Max symbols (default: 10)
        #[arg(long, default_value = "10")]
        limit: usize,
        /// Limit results to a file or directory under the project root
        #[arg(long)]
        path: Option<String>,
        /// Sort symbols by frequency of occurrence (most common first)
        #[arg(long)]
        freq: bool,
    },
    /// Find reverse dependencies of a file
    Rdeps {
        /// File path or pattern
        file: String,
        /// Max importer files (default: 10)
        #[arg(long, default_value = "10")]
        limit: usize,
        /// Limit results to a file or directory under the project root
        #[arg(long)]
        path: Option<String>,
    },
    /// Find outbound dependencies (what a symbol/file calls)
    Deps {
        /// Symbol name or file path
        target: String,
        /// Max dependencies (default: 10)
        #[arg(long, default_value = "10")]
        limit: usize,
        /// Limit results to a file or directory under the project root
        #[arg(long)]
        path: Option<String>,
        /// Print unique file paths only (one per line, for piping)
        #[arg(long)]
        paths_only: bool,
    },
    /// List members of a class/interface
    Members {
        /// Symbol name
        symbol: String,
        /// Max members (default: 10)
        #[arg(long, default_value = "10")]
        limit: usize,
        /// Limit results to a file or directory under the project root
        #[arg(long)]
        path: Option<String>,
        /// Print symbol names only (one per line, for piping)
        #[arg(long)]
        names_only: bool,
    },
    /// Install or dump the scip-cli SKILL.md
    Skill {
        /// Optional file path to write to (creates dirs)
        path: Option<String>,
    },
    /// Run SQL-based analysis (project, file, or symbol)
    Analyze {
        /// Omit for project-wide; directory for scoped project + per-file; file or symbol for focused checks
        target: Option<String>,
        /// Limit results to a file or directory under the project root
        #[arg(long)]
        path: Option<String>,
        /// Max result rows total (default: 20)
        #[arg(long, default_value = "20")]
        limit: usize,
        /// Max rows per check (default: unlimited). --limit remains the global row budget
        #[arg(long)]
        per_check_limit: Option<usize>,
        /// Include tests/, *.test.*, *.spec.* paths in project-wide analyze (default: skip)
        #[arg(long)]
        include_tests: bool,
        /// Comma-separated check tiers: high, medium, low (or 1/2/3). Default: all
        #[arg(long)]
        priority: Option<String>,
        /// Run only named analyze sections (repeatable or comma-separated)
        #[arg(long)]
        check: Vec<String>,
    },
    /// Force re-indexing of the current project
    Reindex {
        /// Index only tsconfig projects under PATH (repeatable; persisted in metadata.json)
        #[arg(long)]
        path: Vec<String>,
        /// Keep external library symbols without definitions (increases index size ~5x)
        #[arg(long)]
        with_external: bool,
        /// Ignore persisted metadata.json; clear it unless scope/exclude flags are set on this run
        #[arg(long)]
        fresh: bool,
    },
}

fn collect_reindex_exclude_groups() -> Vec<Vec<String>> {
    let args: Vec<String> = std::env::args().collect();
    let mut in_reindex = false;
    let mut groups = Vec::new();
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if arg == "reindex" {
            in_reindex = true;
            index += 1;
            continue;
        }
        if !in_reindex {
            index += 1;
            continue;
        }
        if arg == "--exclude" {
            let mut group = Vec::new();
            index += 1;
            while index < args.len() {
                let next = &args[index];
                if next == "--exclude" || next.starts_with('-') {
                    break;
                }
                group.push(next.clone());
                index += 1;
            }
            groups.push(group);
            continue;
        }
        index += 1;
    }
    groups
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Refs {
            symbol,
            limit,
            path,
            paths_only,
        } => {
            commands::refs::main(symbol, limit, path, paths_only)?;
        }
        Commands::Code {
            symbol,
            kind,
            limit,
            path,
            max_lines,
            full,
            offset,
            snippet,
            line_numbers,
        } => {
            commands::code::main(
                symbol,
                kind,
                limit,
                path,
                max_lines,
                full,
                offset,
                snippet,
                line_numbers,
            )?;
        }
        Commands::Search {
            pattern,
            kind,
            limit,
            path,
            names_only,
            paths_only,
        } => {
            commands::search::main(pattern, kind, limit, path, names_only, paths_only)?;
        }
        Commands::Symbols {
            file,
            limit,
            path,
            freq,
        } => {
            commands::symbols::main(file, limit, path, freq)?;
        }
        Commands::Rdeps { file, limit, path } => {
            commands::rdeps::main(file, limit, path)?;
        }
        Commands::Deps {
            target,
            limit,
            path,
            paths_only,
        } => {
            commands::deps::main(target, limit, path, paths_only)?;
        }
        Commands::Members {
            symbol,
            limit,
            path,
            names_only,
        } => {
            commands::members::main(symbol, limit, path, names_only)?;
        }
        Commands::Skill { path } => {
            commands::skill::main(path)?;
        }
        Commands::Analyze {
            target,
            path,
            limit,
            per_check_limit,
            include_tests,
            priority,
            check,
        } => {
            commands::analyze::main(
                target,
                path,
                limit,
                per_check_limit,
                include_tests,
                priority,
                check,
            )?;
        }
        Commands::Reindex {
            path,
            with_external,
            fresh,
        } => {
            let exclude_groups = collect_reindex_exclude_groups();
            commands::reindex::main(path, with_external, exclude_groups, fresh)?;
        }
    }

    Ok(())
}
