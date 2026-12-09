//! Rust worker for tools/speedtest.mjs. Receives the shared cases on stdin.
use mslang::{ParsedScript, Value, parse_program};
use serde_json::{Value as Json, json};
use std::hint::black_box;
use std::io;
use std::time::{Duration, Instant};

fn measure<T>(runs: usize, mut run: impl FnMut() -> T) -> f64 {
    let warmup = Instant::now();
    loop {
        black_box(run());
        if warmup.elapsed() >= Duration::from_millis(200) {
            break;
        }
    }
    let start = Instant::now();
    for _ in 0..runs {
        black_box(run());
    }
    start.elapsed().as_secs_f64() * 1_000.0 / runs as f64
}

fn execute(script: &ParsedScript) -> Value {
    script.create_context().exec().expect("MSLang execution")
}

fn main() {
    let cases: Vec<Json> = serde_json::from_reader(io::stdin().lock()).expect("benchmark cases");
    let mut measurements = Vec::new();
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let source = case["source"].as_str().unwrap();
        let parse = || parse_program(black_box(source)).expect("MSLang syntax");
        let parsed = parse();
        assert_eq!(
            execute(&parsed),
            Value::from_json(&case["expected"]),
            "{name}"
        );
        for mode in ["parse", "full", "cached", "parseAst"] {
            let Some(count) = case.get(mode) else {
                continue;
            };
            let runs = count.as_u64().unwrap() as usize;
            let ms = match mode {
                "parse" => measure(runs, parse),
                "parseAst" => measure(runs, || {
                    let script = parse();
                    black_box(script.to_ast());
                }),
                "full" => measure(runs, || execute(&parse())),
                "cached" => measure(runs, || execute(&parsed)),
                _ => unreachable!(),
            };
            measurements.push(json!({ "name": name, "mode": mode, "runs": runs, "ms": ms }));
        }
    }
    println!("{}", Json::Array(measurements));
}
