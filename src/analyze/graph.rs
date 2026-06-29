// File dependency graph helpers for analyze (cycle detection)

use std::collections::{HashMap, HashSet};

use crate::symbols::cycle_runtime_edge_sql;

pub const FILE_EDGES_SQL: &str = r#"
    SELECT DISTINCT d1.relative_path AS from_file, d2.relative_path AS to_file
    FROM mentions m
    JOIN chunks c ON m.chunk_id = c.id
    JOIN documents d1 ON c.document_id = d1.id
    JOIN defn_enclosing_ranges der ON m.symbol_id = der.symbol_id
    JOIN documents d2 ON der.document_id = d2.id
    JOIN global_symbols gs ON gs.id = der.symbol_id
    WHERE d1.id != d2.id AND m.role != 1
"#;

pub fn fetch_file_edges(conn: &rusqlite::Connection) -> Vec<(String, String)> {
    let sql = format!(
        "{} AND {}",
        FILE_EDGES_SQL,
        cycle_runtime_edge_sql("gs.symbol")
    );
    let mut stmt = conn.prepare(&sql).unwrap();
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .unwrap();
    rows.filter_map(|r| r.ok()).collect()
}

fn tarjan_sccs(graph: &HashMap<String, Vec<String>>, nodes: &HashSet<String>) -> Vec<Vec<String>> {
    let mut index = 0;
    let mut stack = Vec::new();
    let mut on_stack = HashSet::new();
    let mut indices = HashMap::new();
    let mut lowlink = HashMap::new();
    let mut sccs = Vec::new();

    #[allow(clippy::too_many_arguments)]
    fn strongconnect(
        vertex: &str,
        graph: &HashMap<String, Vec<String>>,
        index: &mut usize,
        stack: &mut Vec<String>,
        on_stack: &mut HashSet<String>,
        indices: &mut HashMap<String, usize>,
        lowlink: &mut HashMap<String, usize>,
        sccs: &mut Vec<Vec<String>>,
    ) {
        indices.insert(vertex.to_string(), *index);
        lowlink.insert(vertex.to_string(), *index);
        *index += 1;
        stack.push(vertex.to_string());
        on_stack.insert(vertex.to_string());

        for neighbor in graph.get(vertex).unwrap_or(&vec![]) {
            if !indices.contains_key(neighbor) {
                strongconnect(
                    neighbor, graph, index, stack, on_stack, indices, lowlink, sccs,
                );
                let neighbor_lowlink = *lowlink.get(neighbor).unwrap();
                let vertex_lowlink = lowlink.get_mut(vertex).unwrap();
                *vertex_lowlink = (*vertex_lowlink).min(neighbor_lowlink);
            } else if on_stack.contains(neighbor) {
                let neighbor_index = *indices.get(neighbor).unwrap();
                let vertex_lowlink = lowlink.get_mut(vertex).unwrap();
                *vertex_lowlink = (*vertex_lowlink).min(neighbor_index);
            }
        }

        if lowlink.get(vertex) == indices.get(vertex) {
            let mut component = Vec::new();
            while let Some(w) = stack.pop() {
                on_stack.remove(&w);
                component.push(w.clone());
                if w == vertex {
                    break;
                }
            }
            sccs.push(component);
        }
    }

    for node in nodes {
        if !indices.contains_key(node) {
            strongconnect(
                node,
                graph,
                &mut index,
                &mut stack,
                &mut on_stack,
                &mut indices,
                &mut lowlink,
                &mut sccs,
            );
        }
    }
    sccs
}

fn cycles_in_scc(
    graph: &HashMap<String, Vec<String>>,
    scc_nodes: &[String],
    max_depth: usize,
    limit: usize,
) -> Vec<String> {
    if scc_nodes.len() <= 2 {
        return vec![];
    }

    let scc: HashSet<String> = scc_nodes.iter().cloned().collect();
    let mut subgraph: HashMap<String, Vec<String>> = HashMap::new();
    for src in &scc {
        for dst in graph.get(src).unwrap_or(&vec![]) {
            if scc.contains(dst) {
                subgraph.entry(src.clone()).or_default().push(dst.clone());
            }
        }
    }

    let mut found: HashMap<Vec<String>, String> = HashMap::new();

    let record = |path: &[String], found: &mut HashMap<Vec<String>, String>| {
        let mut min_rotation = path.to_vec();
        for i in 1..path.len() {
            let mut rotated = path[i..].to_vec();
            rotated.extend_from_slice(&path[..i]);
            if rotated < min_rotation {
                min_rotation = rotated;
            }
        }
        found.entry(min_rotation).or_insert_with(|| {
            let mut cycle = path.to_vec();
            cycle.push(path[0].clone());
            cycle.join(" -> ")
        });
    };

    let mut sorted_scc = scc.iter().cloned().collect::<Vec<_>>();
    sorted_scc.sort();

    for origin in &sorted_scc {
        let mut stack: Vec<(String, Vec<String>)> = vec![(origin.clone(), vec![origin.clone()])];
        while let Some((node, path)) = stack.pop() {
            if path.len() > max_depth {
                continue;
            }
            for nxt in subgraph.get(&node).unwrap_or(&vec![]) {
                if nxt == origin && path.len() >= 2 {
                    record(&path, &mut found);
                    if found.len() >= limit {
                        let mut values = found.into_values().collect::<Vec<_>>();
                        values.sort();
                        values.truncate(limit);
                        return values;
                    }
                } else if !path.contains(nxt) {
                    let mut new_path = path.clone();
                    new_path.push(nxt.clone());
                    stack.push((nxt.clone(), new_path));
                }
            }
        }
    }

    let mut values = found.into_values().collect::<Vec<_>>();
    values.sort();
    values.truncate(limit);
    values
}

pub fn find_longer_cycles(
    edges: &[(String, String)],
    max_depth: usize,
    limit: usize,
) -> Vec<String> {
    if limit == 0 || edges.is_empty() {
        return vec![];
    }

    let mut graph: HashMap<String, Vec<String>> = HashMap::new();
    let mut nodes: HashSet<String> = HashSet::new();
    for (src, dst) in edges {
        graph.entry(src.clone()).or_default().push(dst.clone());
        nodes.insert(src.clone());
        nodes.insert(dst.clone());
    }

    let mut found: HashMap<Vec<String>, String> = HashMap::new();
    for component in tarjan_sccs(&graph, &nodes) {
        if component.len() <= 2 {
            continue;
        }
        for line in cycles_in_scc(&graph, &component, max_depth, limit) {
            let path: Vec<&str> = line.split(" -> ").collect();
            let body = &path[..path.len() - 1];
            let body_vec = body.iter().map(|s| s.to_string()).collect::<Vec<_>>();
            let mut min_rotation = body_vec.clone();
            for i in 1..body_vec.len() {
                let mut rotated = body_vec[i..].to_vec();
                rotated.extend_from_slice(&body_vec[..i]);
                if rotated < min_rotation {
                    min_rotation = rotated;
                }
            }
            found.entry(min_rotation).or_insert(line);
            if found.len() >= limit {
                let mut values = found.into_values().collect::<Vec<_>>();
                values.sort();
                values.truncate(limit);
                return values;
            }
        }
    }

    let mut values = found.into_values().collect::<Vec<_>>();
    values.sort();
    values.truncate(limit);
    values
}
