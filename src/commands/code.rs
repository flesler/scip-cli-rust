use crate::output;
use crate::queries;
use crate::session;
use crate::source;
use anyhow::Result;

#[allow(clippy::too_many_arguments)]
pub fn main(
    symbol: Vec<String>,
    kind: Option<String>,
    limit: usize,
    path: Option<String>,
    max_lines: Option<usize>,
    full: bool,
    offset: usize,
    snippet: bool,
    line_numbers: bool,
) -> Result<()> {
    let (db, project_root) = session::setup()?;
    let path_scope = path.as_deref();

    let mut groups = Vec::new();
    for query_name in &symbol {
        let symbols = queries::resolve_symbol(
            &db,
            query_name,
            kind.as_deref(),
            Some(limit + 1),
            path_scope,
        )?;
        if symbols.is_empty() {
            eprintln!("Symbol '{}' not found", query_name);
            continue;
        }
        let trimmed = output::limit_and_warn(symbols, limit, "symbols");
        groups.push((query_name.clone(), trimmed));
    }

    let total = groups.iter().map(|(_, s)| s.len()).sum::<usize>();
    if total == 0 {
        anyhow::bail!("No symbols found");
    }

    let show_headers = total > 1;
    let mut printed = 0;

    for (query_name, symbols) in &groups {
        for (symbol_id, symbol_str, _display_name) in symbols {
            let location = queries::get_def_location(&db, *symbol_id);
            if location.is_none() {
                eprintln!("Warning: no definition location for '{}'", query_name);
                continue;
            }

            let (file_path, start_line, end_line) = location.unwrap();
            let def_lines = (end_line - start_line + 1) as usize;
            let label = output::symbol_output_label(query_name, symbol_str, symbols.len());
            output::maybe_print_symbol_header(&label, show_headers);

            if snippet {
                let lines = source::read_source_lines(
                    &project_root,
                    &file_path,
                    Some(start_line as usize),
                    Some(start_line as usize),
                );
                if lines.is_none() {
                    println!(
                        "{}:{}-{} [file not found]",
                        file_path,
                        start_line + 1,
                        end_line + 1
                    );
                    printed += 1;
                    continue;
                }
                let lines = lines.unwrap();
                let first_line = lines.first().map(|s| s.trim_end()).unwrap_or("");
                let first_line = if line_numbers {
                    format!("{}|{}", start_line + 1, first_line)
                } else {
                    first_line.to_string()
                };
                println!(
                    "{}:{}-{} {}",
                    file_path,
                    start_line + 1,
                    end_line + 1,
                    first_line
                );
                printed += 1;
                continue;
            }

            let lines = source::read_source_lines(
                &project_root,
                &file_path,
                Some(start_line as usize),
                Some(end_line as usize),
            );
            if lines.is_none() {
                println!(
                    "{}:{}-{} [file not found]",
                    file_path,
                    start_line + 1,
                    end_line + 1
                );
                printed += 1;
                continue;
            }

            let lines = lines.unwrap();
            if offset >= lines.len() {
                eprintln!(
                    "Warning: offset {} is beyond definition (lines {}-{})",
                    offset,
                    start_line + 1,
                    end_line + 1
                );
                println!("{}:{}-{}", file_path, start_line + 1, end_line + 1);
                printed += 1;
                continue;
            }

            let (body, truncated, shown_start, shown_end) = output::format_def_body(
                Some(lines),
                start_line,
                end_line,
                if full { None } else { max_lines },
                if full { None } else { Some(0) },
                offset,
                line_numbers,
            );

            println!("{}:{}-{}", file_path, start_line + 1, end_line + 1);
            println!("{}", body);

            if truncated {
                let lines_shown = (shown_end - shown_start + 1) as usize;
                let line_limited = max_lines.map(|m| lines_shown >= m).unwrap_or(false);
                if line_limited && offset + lines_shown < def_lines {
                    output::print_def_truncation_notice(query_name, offset, lines_shown, def_lines);
                }
            }
            printed += 1;
        }
    }

    if printed == 0 {
        anyhow::bail!("No definitions found");
    }

    Ok(())
}
