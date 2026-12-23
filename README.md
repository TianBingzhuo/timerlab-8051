# TimerLab 8051

**Why does a 1 ms timer start at `0xFC18`?** · [中文版](README.zh-CN.md)

A small Rust command-line tool for classic 8051 timers. Enter a clock and a timing target. Inspect the ranked plans, then ask for C51 source for the first one.

## Follow one millisecond

With Rust stable and Cargo installed, run this from the project root.

```sh
cargo run --locked -- 12 period-ms 1
```

The first candidate should include these two lines.

```text
candidate=1 classic_mode=1 counts=1000 repeats=1 TH=0xFC TL=0x18
period_seconds=1/1000 frequency_hz=1000 error_sign=Equal error_ppm_magnitude=0
```

In this model the 12 MHz oscillator is divided by 12. A tick takes 1 µs, so a millisecond takes 1,000 ticks. A 16-bit up-counter overflows at 65,536. Subtract 1,000 and you get 64,536, or `0xFC18`.

```sh
cargo run --locked -- 12 period-ms 1 --init
```

The generated initializer puts `0xFC` into TH0 and `0x18` into TL0. Changing the last digit to 9 would give you 999 ticks. [A process-level test](crates/cli/tests/worked_examples.rs) reads the two bytes back from the generated source and checks the arithmetic.

## Try two less obvious cases

| Arguments after `--` | First plan | Why |
|---|---|---|
| `12 period-ms 0.25` | Mode 2, 250 counts, TH0 = TL0 = `0x06` | Both modes can hit the target. Automatic reload wins the tie. |
| `12 frequency-hz 410000` | Mode 2, 3 counts | The ideal period is about 2.44 ticks. Rounding to 2 gives 500 kHz. Three ticks give about 333.33 kHz, closer to the requested frequency. |

The second case illustrates a ranking rule. The software does not estimate whether the CPU can service interrupts at that rate.

## Command line

```text
timerlab-cli CLOCK_MHZ (period-ms|frequency-hz|square-hz) TARGET [MAX_REPEATS]
             [--init | --example (counted|coalesced)]
```

- Use positive decimal values. The default repeat bound is 1. Raise it up to 4,096 to allow a target to span several overflows.
- `--init` writes a stopped timer initializer to standard output and diagnostics to standard error. The initializer leaves global interrupts alone.
- `--example counted` emits a complete event example with a saturating pending count. `--example coalesced` merges pending events into one flag. Square-wave targets support planning and initialization only.
- The CLI uses classic Timer 0, oscillator ÷ 12, modes 1 and 2. The library includes separate [split timer](crates/core/src/split.rs) and [UART](crates/core/src/uart.rs) APIs.

## Reproduce the checks

```sh
cargo test --workspace --locked
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
```

The first build needs the dependencies in [Cargo.lock](Cargo.lock). With those cached, Cargo can build and test offline. The Rust checks exercise [rational arithmetic](crates/core/src/ratio.rs), [ranking](crates/core/src/timer.rs), [source generation](crates/codegen/src/lib.rs) and CLI behavior. They run without hardware or a C51 toolchain.

**Measurement limits.** All intervals are nominal. Oscillator tolerance, interrupt latency, software reload time and lost overflows can change the observed behavior. Generated C targets the Keil C51 `REG51.H` interface. Bring your own compatible tools for C compilation. This edition carries no board measurements.

## Contributing

The maintainer has limited time and uses AI tools for maintenance and occasional refactoring. The maintainer aims to review and merge well-tested changes that fit the project. There is no fixed review or release schedule, and not every pull request can be merged.

Bug reports and pull requests are welcome. A useful report includes the command, expected register bytes and actual output. For timing measurements, include the exact chip, clock and measurement method.

Maintained by Bingzhuo Tian. AI tools including Codex contributed to implementation, tests and documentation. This portable edition contains the classic calculation path from TimerLab. Its version numbers are independent of the desktop application.

[Apache-2.0](LICENSE) · [Notices](NOTICE)
