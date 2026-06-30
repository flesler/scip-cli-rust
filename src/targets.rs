pub fn looks_like_file_target(target: &str) -> bool {
    if target.contains('/') || target.contains('\\') {
        return true;
    }
    let lower = target.to_lowercase();
    lower.ends_with(".ts")
        || lower.ends_with(".tsx")
        || lower.ends_with(".js")
        || lower.ends_with(".jsx")
        || lower.ends_with(".mjs")
        || lower.ends_with(".cjs")
        || lower.ends_with(".py")
        || lower.ends_with(".go")
        || lower.ends_with(".rs")
}
