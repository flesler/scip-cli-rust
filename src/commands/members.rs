use crate::output;
use crate::queries;
use crate::session;
use crate::source;
use crate::symbols;
use anyhow::Result;

fn member_source_patterns(
    member_symbol: &str,
    short: &str,
    kind: &symbols::SymbolKind,
) -> (String, Option<String>) {
    let ts_pattern = if member_symbol.contains("<constructor>") {
        r"^\s*constructor\s*\(".to_string()
    } else if member_symbol.contains("<get>") {
        format!(
            r"^\s*(?:public\s+|private\s+|protected\s+|static\s+|readonly\s+)*get\s+{}\s*\(",
            regex::escape(short)
        )
    } else if member_symbol.contains("<set>") {
        format!(
            r"^\s*(?:public\s+|private\s+|protected\s+|static\s+|readonly\s+)*set\s+{}\s*\(",
            regex::escape(short)
        )
    } else {
        format!(
            r"^\s*(?:public\s+|private\s+|protected\s+|static\s+|readonly\s+)*{}\s*\??\s*[:=(]",
            regex::escape(short)
        )
    };

    let py_pattern = match kind {
        symbols::SymbolKind::Method => Some(format!(
            r"^\s*(?:async\s+)?def\s+{}\s*\(",
            regex::escape(short)
        )),
        symbols::SymbolKind::Property => Some(format!(r"^\s*{}\s*[=:]", regex::escape(short))),
        symbols::SymbolKind::Class => {
            Some(format!(r"^\s*class\s+{}\s*[:\(]", regex::escape(short)))
        }
        _ => None,
    };

    (ts_pattern, py_pattern)
}

pub fn main(symbol: String, limit: usize, path: Option<String>, names_only: bool) -> Result<()> {
    let (db, project_root) = session::setup()?;
    let path_scope = path.as_deref();

    let resolved = queries::resolve_symbol(&db, &symbol, None, Some(1), path_scope)?;
    if resolved.is_empty() {
        eprintln!("Symbol '{}' not found", symbol);
        std::process::exit(1);
    }

    let (symbol_id, _, _) = &resolved[0];
    let symbol_id = *symbol_id;
    let members = queries::get_members(&db, symbol_id)?;

    if members.is_empty() {
        eprintln!("No members found for '{}'", symbol);
        std::process::exit(1);
    }

    let members = output::limit_and_warn(members, limit, "members");

    let parent_def = queries::get_def_location(&db, symbol_id);
    let parent_file = parent_def.as_ref().map(|d| d.0.clone());
    let parent_start = parent_def.as_ref().map(|d| d.1);
    let parent_end = parent_def.as_ref().map(|d| d.2);

    let needs_lookup = members.iter().any(|m| m.3.is_none());
    let source_lines = if let (Some(pf), Some(ps)) = (parent_file.as_ref(), parent_start) {
        if needs_lookup {
            let ps = ps as usize;
            let pe = parent_end.map(|e| e as usize);
            source::read_source_lines(&project_root, pf, Some(ps), pe)
        } else {
            None
        }
    } else {
        None
    };

    let is_python = parent_file
        .as_ref()
        .map(|f| f.ends_with(".py"))
        .unwrap_or(false);

    for (_member_id, member_symbol, _member_name, mut start_line, mut end_line) in members {
        let kind = symbols::infer_kind(&member_symbol);
        let short = symbols::extract_leaf_name(&member_symbol);

        if start_line.is_none() {
            if let Some(ref lines) = source_lines {
                let (ts_pattern, py_pattern) =
                    member_source_patterns(&member_symbol, &short, &kind);
                let patterns: Vec<String> = if is_python {
                    let mut p = Vec::new();
                    if let Some(ref py) = py_pattern {
                        p.push(py.clone());
                    }
                    p.push(ts_pattern);
                    p
                } else {
                    let mut p = vec![ts_pattern];
                    if let Some(ref py) = py_pattern {
                        p.push(py.clone());
                    }
                    p
                };

                let ps = parent_start.unwrap();
                for (i, line) in lines.iter().enumerate() {
                    if patterns.iter().any(|pat| {
                        regex::Regex::new(pat)
                            .map(|re| re.is_match(line))
                            .unwrap_or(false)
                    }) {
                        start_line = Some(ps + i as i64);
                        end_line = start_line;
                        break;
                    }
                }
            }
        }

        if names_only {
            println!("{}", short);
            continue;
        }

        let line_info = output::format_line_range(start_line, end_line, "-");
        println!("{} {} {}", line_info, kind, short);
    }

    Ok(())
}
