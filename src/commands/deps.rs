use crate::output;
use crate::paths;
use crate::queries;
use crate::session;
use crate::symbols;
use anyhow::Result;

pub fn main(target: String, limit: usize, path: Option<String>, paths_only: bool) -> Result<()> {
    let (db, _project_root) = session::setup()?;
    let path_scope = path.as_deref();

    let is_file = target.ends_with(".ts")
        || target.ends_with(".tsx")
        || target.ends_with(".js")
        || target.ends_with(".jsx");

    let deps = if is_file {
        let file_path = queries::resolve_file(&db, &target, path_scope)?;
        if file_path.is_empty() {
            eprintln!("File '{}' not found", target);
            return Ok(());
        }
        queries::get_deps_for_file(&db, &file_path[0], Some(limit + 1))?
    } else {
        let resolved = queries::resolve_symbol(&db, &target, None, Some(1), path_scope)?;
        if resolved.is_empty() {
            eprintln!("Symbol '{}' not found", target);
            return Ok(());
        }
        let (symbol_id, _, _) = &resolved[0];
        queries::get_deps_for_symbol(&db, *symbol_id, Some(limit + 1))?
    };

    if deps.is_empty() {
        eprintln!("No dependencies found for '{}'", target);
        return Ok(());
    }

    let deps = output::limit_and_warn(deps, limit, "dependencies");

    if paths_only {
        let mut unique_paths: Vec<String> = deps
            .iter()
            .filter_map(|(_, _, _, path, _)| path.clone())
            .collect::<std::collections::HashSet<_>>()
            .into_iter()
            .collect();
        unique_paths.sort();
        for path in unique_paths {
            if paths::path_in_scope(&path, path_scope) {
                println!("{}", path);
            }
        }
    } else {
        for (_id, symbol, display, path, line) in deps {
            let name = display.unwrap_or_else(|| symbols::extract_leaf_name(&symbol));
            if let (Some(p), Some(l)) = (path, line) {
                if paths::path_in_scope(&p, path_scope) {
                    println!("{}:{}  {}", p, l + 1, name);
                }
            } else {
                println!("{}", name);
            }
        }
    }

    Ok(())
}
