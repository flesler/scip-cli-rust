use std::env;

use crate::symbols;

pub const DEFAULT_MAX_DEF_LINES: usize = 80;
pub const DEFAULT_MAX_DEF_CHARS: usize = 32_000;

fn ambiguous_label(symbol_str: &str) -> String {
    if symbol_str.starts_with("scip-") {
        let leaf = symbols::extract_leaf_name(symbol_str);
        if let Some(rel_path) = symbols::extract_file_path_from_symbol(symbol_str) {
            return format!("{} ({})", leaf, rel_path);
        }
        return leaf;
    }
    symbol_str.to_string()
}

pub fn symbol_output_label(query_name: &str, symbol_str: &str, matches_for_query: usize) -> String {
    if matches_for_query > 1 {
        ambiguous_label(symbol_str)
    } else {
        query_name.to_string()
    }
}

pub fn maybe_print_symbol_header(label: &str, show_header: bool) {
    if show_header {
        println!("{}", label);
    }
}

#[allow(dead_code)]
pub fn warn_ambiguous(name: &str, matches: &[(i64, String, Option<String>)], context: &str) {
    if matches.len() <= 1 {
        return;
    }
    let label = ambiguous_label(&matches[0].1);
    eprintln!(
        "Ambiguous {} '{}' ({} matches). Using first match: {}",
        context,
        name,
        matches.len(),
        label
    );
}

pub fn warn_ambiguous_refs(
    name: &str,
    matches: &[(i64, String, Option<String>)],
    conn: &rusqlite::Connection,
) {
    if matches.len() <= 1 {
        return;
    }
    let mut parts = Vec::new();
    for (sym_id, sym_str, _) in matches {
        let label = ambiguous_label(sym_str);
        let count = crate::queries::symbol_external_ref_count(conn, *sym_id);
        parts.push(format!("{} ext_refs={}", label, count));
    }
    eprintln!(
        "Ambiguous symbol '{}' ({} matches). Use --path to narrow. {}",
        name,
        matches.len(),
        parts.join("; ")
    );
}

pub fn format_line_range(start_line: Option<i64>, end_line: Option<i64>, sep: &str) -> String {
    match (start_line, end_line) {
        (Some(s), Some(e)) => format!("{}{}{}", s + 1, sep, e + 1),
        (Some(s), None) => format!("{}{}?", s + 1, sep),
        _ => "??".to_string(),
    }
}

pub fn limit_and_warn<T>(items: Vec<T>, limit: usize, label: &str) -> Vec<T> {
    if items.len() > limit {
        eprintln!(
            "# Warning: more than {} {}, showing first {}",
            limit, label, limit
        );
    }
    items.into_iter().take(limit).collect()
}

#[allow(dead_code)]
pub fn resolve_max_def_lines(cli_value: Option<usize>) -> anyhow::Result<usize> {
    if let Some(v) = cli_value {
        return Ok(v);
    }
    if let Ok(env_val) = env::var("SCIP_CLI_MAX_DEF_LINES") {
        let value: usize = env_val.parse().map_err(|_| {
            anyhow::anyhow!(
                "Invalid SCIP_CLI_MAX_DEF_LINES: expected an integer, got {:?}",
                env_val
            )
        })?;
        return Ok(value);
    }
    Ok(DEFAULT_MAX_DEF_LINES)
}

pub fn format_def_body(
    lines: Option<Vec<String>>,
    start_line: i64,
    end_line: i64,
    max_lines: Option<usize>,
    max_chars: Option<usize>,
    offset: usize,
    line_numbers: bool,
) -> (String, bool, i64, i64) {
    let lines = match lines {
        Some(l) => l,
        None => {
            return (
                "(could not read source)".to_string(),
                false,
                start_line,
                end_line,
            )
        }
    };

    let max_lines = max_lines.unwrap_or(DEFAULT_MAX_DEF_LINES);
    let max_chars = max_chars.unwrap_or(DEFAULT_MAX_DEF_CHARS);

    if max_lines == 0 && max_chars == 0 {
        let body = lines.join("\n").trim_end_matches('\n').to_string();
        let body = if line_numbers {
            add_line_numbers(&body, start_line)
        } else {
            body
        };
        return (body, false, start_line, end_line);
    }

    let mut selected = lines;
    let mut truncated = false;
    let mut current_start = start_line;

    if offset > 0 {
        selected = selected.into_iter().skip(offset).collect();
        current_start += offset as i64;
    }

    if max_lines > 0 && selected.len() > max_lines {
        selected = selected.into_iter().take(max_lines).collect();
        truncated = true;
    }

    let mut body = selected.join("\n").trim_end_matches('\n').to_string();

    if max_chars > 0 && body.len() > max_chars {
        body = format!("{}...\n", &body[..max_chars].trim_end_matches('\n'));
        truncated = true;
    }

    if line_numbers {
        body = add_line_numbers(&body, current_start);
    }

    let shown_end = if selected.is_empty() {
        current_start
    } else {
        current_start + selected.len() as i64 - 1
    };

    (body, truncated, current_start, shown_end)
}

fn add_line_numbers(body: &str, start_line: i64) -> String {
    body.lines()
        .enumerate()
        .map(|(i, line)| format!("{}|{}", start_line + i as i64 + 1, line))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn print_def_truncation_notice(
    query_name: &str,
    body_offset: usize,
    lines_shown: usize,
    def_body_lines: usize,
) {
    let next_offset = body_offset + lines_shown;
    if next_offset >= def_body_lines {
        return;
    }
    let at_line = body_offset + lines_shown;
    eprintln!(
        "Warning: truncated at line {}/{} of definition. Continue: code --offset {} {}",
        at_line, def_body_lines, next_offset, query_name
    );
}
