//! Check the worked examples through the same process interface used by readers.
use std::process::{Command, Output};

fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_timerlab-cli"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn one_millisecond_round_trips_through_the_generated_registers() {
    let result = cli(&["12", "period-ms", "1", "--init"]);
    assert!(result.status.success());
    let source = String::from_utf8(result.stdout).unwrap();
    let register = |prefix: &str| {
        let digits = source
            .lines()
            .find_map(|line| line.trim().strip_prefix(prefix))
            .unwrap()
            .strip_suffix(';')
            .unwrap();
        u8::from_str_radix(digits, 16).unwrap()
    };
    let reload = u16::from_be_bytes([register("TH0 = 0x"), register("TL0 = 0x")]);
    assert_eq!(reload, 0xFC18);
    assert_eq!(65536 - u32::from(reload), 1000);
    assert_eq!(65536 - u32::from(reload + 1), 999);
    assert!(!source.contains("TR0 = 1"));
    assert!(!source.contains("EA = 1"));
}

#[test]
fn short_period_tie_favors_auto_reload() {
    let result = cli(&["12", "period-ms", "0.25"]);
    assert!(result.status.success());
    let plan = String::from_utf8(result.stdout).unwrap();
    assert!(plan.contains("candidate=1 classic_mode=2 counts=250 repeats=1 TH=0x06 TL=0x06"));
    assert!(plan.contains("candidate=2 classic_mode=1 counts=250 repeats=1 TH=0xFF TL=0x06"));
}

#[test]
fn frequency_ranking_beats_rounding_to_the_nearest_period() {
    let result = cli(&["12", "frequency-hz", "410000"]);
    assert!(result.status.success());
    let plan = String::from_utf8(result.stdout).unwrap();
    assert!(plan.contains("candidate=1 classic_mode=2 counts=3"));
    assert!(plan.contains("frequency_hz=1000000/3"));
}

#[test]
fn invalid_inputs_cannot_produce_partial_c_source() {
    for args in [
        &["0", "period-ms", "1", "--init"][..],
        &["12", "period-ms", "0", "--init"],
        &["12", "period-ms", "1", "4097", "--init"],
        &["12", "frequency-hz", "1e3", "--init"],
    ] {
        let result = cli(args);
        assert_eq!(result.status.code(), Some(2));
        assert!(result.stdout.is_empty());
        assert!(!result.stderr.is_empty());
    }
}
