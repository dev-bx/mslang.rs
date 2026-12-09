#[path = "support/host.rs"]
mod host;
#[path = "support/runner.rs"]
mod runner;

macro_rules! reference {
    ($id:ident,$name:literal) => {
        #[test]
        #[allow(non_snake_case)]
        fn $id() {
            runner::group($name, false);
        }
    };
    ($id:ident,$name:literal,$extra:ident) => {
        #[test]
        #[allow(non_snake_case)]
        fn $id() {
            host::$extra();
            runner::group($name, true);
        }
    };
}
include!("support/groups.rs");

#[test]
fn fuzz_seed_1() {
    for line in include_str!("fuzz-seed-1.jsonl").lines() {
        let case: serde_json::Value = serde_json::from_str(line).unwrap();
        runner::check(&case, &case["ts"]);
    }
}
