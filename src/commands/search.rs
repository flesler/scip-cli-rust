use crate::output;
use crate::queries;
use crate::session;
use crate::symbols;
use anyhow::Result;

pub fn main(
    pattern: Vec<String>,
    kind: Option<String>,
    limit: usize,
    path: Option<String>,
    names_only: bool,
    paths_only: bool,
) -> Result<()> {
    let (db, _project_root) = session::setup()?;
    let path_scope = path.as_deref();

    let mut all_results = Vec::new();

    for pat in &pattern {
        let symbols =
            queries::resolve_symbol(&db, pat, kind.as_deref(), Some(limit + 1), path_scope)?;
        if symbols.is_empty() {
            continue;
        }
        all_results.extend(symbols);
    }

    if all_results.is_empty() {
        eprintln!("No symbols found matching pattern(s)");
        return Ok(());
    }

    let results = output::limit_and_warn(all_results, limit, "results");

    if paths_only {
        let mut unique_paths: Vec<String> = results
            .iter()
            .filter_map(|(id, _, _)| queries::get_def_location(&db, *id).map(|(path, _, _)| path))
            .collect::<std::collections::HashSet<_>>()
            .into_iter()
            .collect();
        unique_paths.sort();
        for path in unique_paths {
            println!("{}", path);
        }
    } else if names_only {
        for (_id, symbol, display) in results {
            let name = display.unwrap_or_else(|| symbols::extract_leaf_name(&symbol));
            println!("{}", name);
        }
    } else {
        for (id, symbol, display) in results {
            let name = display.unwrap_or_else(|| symbols::extract_leaf_name(&symbol));
            let kind = symbols::infer_kind(&symbol);

            if let Some((path, start_line, end_line)) = queries::get_def_location(&db, id) {
                println!(
                    "{}:{}-{} {} {}",
                    path,
                    start_line + 1,
                    end_line + 1,
                    kind,
                    name
                );
            } else {
                println!("{} {}", kind, name);
            }
        }
    }

    Ok(())
}
