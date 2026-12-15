#![forbid(unsafe_code)]
use timerlab_codegen::{classic_c51_event_example, DeliveryPolicy};
use timerlab_core::*;
fn main() {
    if let Err(e) = run() {
        eprintln!("timerlab-cli: {e}");
        std::process::exit(2);
    }
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.is_empty() || a[0] == "--help" {
        println!(
            "TimerLab development CLI (nominal model, not hardware-certified)\nUsage: timerlab-cli <clock-MHz> <period-ms|frequency-hz|square-hz> <target> [max-repeats] [--init | --example counted|coalesced]\nExample: timerlab-cli 12 period-ms 1\nExample: timerlab-cli 12 period-ms 1000 100\nExample: timerlab-cli 12 period-ms 1000 100 --example counted\nExample: timerlab-cli 12 frequency-hz 410000\nOnly classical /12 T0, modes 1/2. max-repeats defaults to 1; bound 4096.\n--init and --example emit C source to stdout and diagnostics to stderr.\n--example requires an explicit delivery policy.\ncounted: 16-bit pending count, saturation reports dropped events; coalesced: one pending flag.\nNeither policy guarantees lossless hardware interrupt service; square-wave examples are refused.\nOutput is exact fractions, not polished locale-dependent UI formatting."
        );
        return Ok(());
    }
    if a.len() < 3 {
        return Err("invalid argument count; use --help".into());
    }
    let hz = Ratio::parse_decimal(&a[0])?.checked_mul(Ratio::integer(1_000_000))?;
    let v = Ratio::parse_decimal(&a[2])?;
    let (target, purpose) = match a[1].as_str() {
        "period-ms" => (
            Target::PeriodSeconds(v.checked_div(Ratio::integer(1000))?),
            Purpose::Event,
        ),
        "frequency-hz" => (Target::FrequencyHz(v), Purpose::Event),
        "square-hz" => (Target::FrequencyHz(v), Purpose::SquareWave),
        _ => return Err("unknown target kind".into()),
    };
    let mut repeats = 1u32;
    let mut init = false;
    let mut seen_repeats = false;
    let mut example = None;
    let mut extra = a[3..].iter();
    while let Some(arg) = extra.next() {
        match arg.as_str() {
            "--init" => {
                if init {
                    return Err("duplicate --init".into());
                }
                init = true;
            }
            "--example" => {
                if example.is_some() {
                    return Err("duplicate --example".into());
                }
                example = Some(match extra.next().map(String::as_str) {
                    Some("counted") => DeliveryPolicy::CountPending,
                    Some("coalesced") => DeliveryPolicy::Coalesce,
                    _ => {
                        return Err(
                            "--example requires counted or coalesced; there is no default".into(),
                        );
                    }
                });
            }
            option if option.starts_with('-') => {
                return Err(format!("unknown option: {option}").into());
            }
            value => {
                if seen_repeats {
                    return Err("duplicate repeat bound".into());
                }
                repeats = value.parse()?;
                seen_repeats = true;
            }
        }
    }
    if init && example.is_some() {
        return Err("choose either --init or --example".into());
    }
    if example.is_some() && purpose == Purpose::SquareWave {
        return Err(
            "full examples support event targets only; square-wave edge timing is not modelled"
                .into(),
        );
    }
    let req = Request {
        clock: Clock::new(hz, 12)?,
        target,
        purpose,
        timer: Timer::T0,
    };
    let result = recommend(
        req,
        Search {
            max_repeats: repeats,
            include_mode0: false,
        },
    )?;
    let generated = example
        .map(|policy| classic_c51_event_example(&result.plans[0], policy, true))
        .transpose()?;
    let code_only_stdout = init || generated.is_some();
    let emit = |text: String| {
        if code_only_stdout {
            eprintln!("{text}");
        } else {
            println!("{text}");
        }
    };
    emit(format!(
        "evaluated_candidates={} max_repeats={} top_three_complete={}",
        result.evaluated_candidates, result.searched_max_repeats, result.top_three_complete
    ));
    for (i, p) in result.plans.iter().enumerate() {
        emit(format!(
            "candidate={} classic_mode={} counts={} repeats={} TH=0x{:02X} TL=0x{:02X}\nperiod_seconds={} frequency_hz={} error_sign={:?} error_ppm_magnitude={}\nwarnings={}",
            i + 1,
            p.behavior().classic_mode(),
            p.counts(),
            p.repeats(),
            p.registers().th,
            p.registers().tl,
            p.actual_period_seconds(),
            p.actual_frequency_hz()
                .map(|v| v.to_string())
                .unwrap_or_else(|_| "unrepresentable".into()),
            p.error_sign(),
            p.error_ppm_magnitude()
                .map(|v| v.to_string())
                .unwrap_or_else(|_| "unrepresentable".into()),
            p.warnings().join(",")
        ));
    }
    if init {
        print!(
            "{}",
            timerlab_codegen::classic_c51_initializer(&result.plans[0], true)?
        );
    }
    if let Some(code) = generated {
        print!("{code}");
    }
    Ok(())
}
