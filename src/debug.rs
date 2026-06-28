use std::env;

pub fn debug_log(message: &str) {
    if env::var("SCIP_CLI_DEBUG").is_ok() {
        eprintln!("{}", message);
    }
}
