use std::env;

pub fn is_debug() -> bool {
    env::var("SCIP_CLI_DEBUG").is_ok()
}

pub fn debug_log(message: &str) {
    if is_debug() {
        eprintln!("{}", message);
    }
}
