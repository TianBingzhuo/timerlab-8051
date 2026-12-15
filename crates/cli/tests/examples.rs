use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_timerlab-cli"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn initializer_stdout_is_source_and_diagnostics_are_separate() {
    let result = run(&["12", "period-ms", "1", "--init"]);
    assert!(result.status.success());
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(text.starts_with("/* CLASSIC 8051"));
    assert!(text.contains("#include <REG51.H>"));
    assert!(text.contains("void timer0_init(void)"));
    assert!(!text.contains("void main(void)"));
    assert!(!text.contains("candidate="));
    assert!(String::from_utf8(result.stderr)
        .unwrap()
        .contains("candidate=1 classic_mode=1 counts=1000"));
}

#[test]
fn high_precision_recommendation_reaches_the_valid_best_plan() {
    let result = run(&[
        "12",
        "frequency-hz",
        "1.0000000000000000000000000000000000001",
        "16",
    ]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(text.contains("candidate=1 classic_mode=1 counts=62500 repeats=16"));
    assert!(text.contains("top_three_complete=false"));
}

#[test]
fn example_stdout_is_source_and_diagnostics_are_separate() {
    for (policy, marker) in [("counted", "COUNT_PENDING"), ("coalesced", "COALESCE")] {
        let result = run(&["12", "period-ms", "1000", "100", "--example", policy]);
        assert!(result.status.success());
        let text = String::from_utf8(result.stdout).unwrap();
        assert!(text.starts_with("/* TimerLab CLASSIC"));
        assert!(text.contains(marker));
        assert!(text.contains("void main(void)"));
        assert!(!text.contains("candidate="));
        assert!(String::from_utf8(result.stderr)
            .unwrap()
            .contains("candidate=1"));
    }
}

#[test]
fn examples_require_explicit_unambiguous_event_policy() {
    for args in [
        vec!["12", "period-ms", "1", "--example"],
        vec!["12", "period-ms", "1", "--example", "default"],
        vec!["12", "period-ms", "1", "--example", "counted", "--init"],
        vec![
            "12",
            "period-ms",
            "1",
            "--example",
            "counted",
            "--example",
            "coalesced",
        ],
        vec!["12", "square-hz", "1000", "--example", "counted"],
    ] {
        let result = run(&args);
        assert_eq!(result.status.code(), Some(2));
        assert!(result.stdout.is_empty());
        assert!(!result.stderr.is_empty());
    }
}
