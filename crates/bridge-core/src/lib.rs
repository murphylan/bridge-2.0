//! Bootstrap only; no production runtime.
#![forbid(unsafe_code)]
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
#[cfg(test)]
mod tests {
    #[test]
    fn bootstrap_version() { assert_eq!(super::VERSION, "0.1.0"); }
}
