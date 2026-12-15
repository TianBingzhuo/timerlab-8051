//! Restricted classic 8051 /12 Keil C51 source generation from immutable plans.
//! Nominal calculations do not certify ISR timing or event losslessness.
#![forbid(unsafe_code)]
use timerlab_core::{Error, Purpose, Timer, ValidatedPlan};

mod split;
pub use split::{classic_c51_split_event_example, classic_c51_split_initializer};
mod split_uart;
pub use split_uart::{classic_c51_split_uart_event_example, classic_c51_split_uart_initializer};

/// Explicit delivery semantics. There is intentionally no default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeliveryPolicy {
    /// A saturating 16-bit count; discarded events set a sticky delivery notice.
    CountPending,
    /// Repeated events merge into one pending flag and set a sticky notice.
    Coalesce,
}

/// No arbitrary header paths or template code are accepted from a profile.
/// This backend is explicitly the CLASSIC Keil REG51.H contract, not a vendor MCU claim.
pub fn classic_c51_initializer(plan: &ValidatedPlan, teaching: bool) -> Result<String, Error> {
    if plan.request().clock.divider() != 12 {
        return Err(Error::Unsupported);
    }
    let n = match plan.request().timer {
        Timer::T0 => 0,
        Timer::T1 => 1,
    };
    let mask = if n == 0 { 0xf0 } else { 0x0f };
    let mode = plan.behavior().classic_mode() << (n * 4);
    let r = plan.registers();
    let mut out = format!(
        "/* CLASSIC 8051 /12; Keil C51 REG51.H. Not hardware-validated.\n * Nominal clock: {} Hz. Counts: {}. Required repeats: {}.\n * Initialization only; no EA change, no interrupt enable, no timer start.\n * Reload/ISR latency and clock tolerance are NOT compensated.\n */\n#include <REG51.H>\n\nvoid timer{}_init(void)\n{{\n",
        plan.request().clock.hz(),
        plan.counts(),
        plan.repeats(),
        n
    );
    if teaching {
        out.push_str("    /* Stop the selected timer and disable only its interrupt. */\n");
    }
    out.push_str(&format!("    TR{n} = 0;\n    ET{n} = 0;\n"));
    if teaching {
        out.push_str("    /* Preserve the other timer's TMOD nibble; GATE=0, C/T=0. */\n");
    }
    out.push_str(&format!("    TMOD = (TMOD & 0x{mask:02X}) | 0x{mode:02X};\n    TH{n} = 0x{:02X};\n    TL{n} = 0x{:02X};\n    TF{n} = 0;\n}}\n",r.th,r.tl));
    Ok(out)
}
/// Generate a standalone event example. The selected timer/vector and generated state
/// must have one owner. Consumers are main-only, not reentrant or callable from ISRs.
/// Main enables EA at startup; consumer critical sections restore the previous EA state.
/// Manual modes stop/reload/restart and add uncompensated latency. Square waves are refused.
pub fn classic_c51_event_example(
    plan: &ValidatedPlan,
    policy: DeliveryPolicy,
    teaching: bool,
) -> Result<String, Error> {
    if plan.request().purpose != Purpose::Event
        || plan.repeats() == 0
        || plan.repeats() > u32::from(u16::MAX)
    {
        return Err(Error::Unsupported);
    }
    let initializer = classic_c51_initializer(plan, teaching)?;
    let n = match plan.request().timer {
        Timer::T0 => 0,
        Timer::T1 => 1,
    };
    let vector = if n == 0 { 1 } else { 3 };
    let r = plan.registers();
    let policy_note = match policy {
        DeliveryPolicy::CountPending => {
            "COUNT_PENDING: a 16-bit count saturates at 65535; further events are dropped."
        }
        DeliveryPolicy::Coalesce => {
            "COALESCE: at most one event is pending; further events intentionally merge."
        }
    };
    let mut out = format!(
        "/* TimerLab CLASSIC 8051 event example; Keil C51, REG51.H.\n * {policy_note}\n * timerlab_delivery_notice is sticky until main takes it; it is NOT a loss count.\n * Hardware overflow flags can merge before the ISR runs, without a software notice.\n * No absolute losslessness, ISR schedulability or measured timing is promised.\n * Own Timer {n}, its interrupt vector and all timerlab_* state exclusively.\n * Do not use this timer for UART baud generation or other concurrent functions.\n * Consumer helpers are MAIN-ONLY; do not call them from an ISR or reentrantly.\n * Main explicitly enables EA; consumer critical sections restore the prior EA state.\n * Nominal first overflow: {} s; nominal event interval: {} s.\n * Clock tolerance, ISR latency and stopped-counter reload time are NOT compensated.\n * Do not use these callbacks to generate precise square-wave edges.\n */\n\n{initializer}\n",
        plan.first_tick_seconds(),
        plan.actual_period_seconds()
    );
    out.push_str("/* Fail compilation if unsigned int does not have the C51 16-bit width. */\ntypedef char timerlab_uint16_required[(sizeof(unsigned int) == 2) ? 1 : -1];\n\n");
    out.push_str(&format!(
        "#define TIMERLAB_REPEATS {}u\nstatic volatile unsigned int timerlab_ticks_left;\n",
        plan.repeats()
    ));
    out.push_str(match policy {
        DeliveryPolicy::CountPending => "static volatile unsigned int timerlab_pending;\n",
        DeliveryPolicy::Coalesce => "static volatile unsigned char timerlab_pending;\n",
    });
    out.push_str("static volatile unsigned char timerlab_delivery_notice;\n\n");
    out.push_str(&format!(
        "void timerlab_timer{n}_isr(void) interrupt {vector}\n{{\n"
    ));
    if plan.behavior().manual_reload() {
        out.push_str(&format!("    /* Stop before writing both reload bytes; this adds uncompensated dead time. */\n    TR{n} = 0;\n    TH{n} = 0x{:02X};\n    TL{n} = 0x{:02X};\n    TF{n} = 0;\n    TR{n} = 1;\n",r.th,r.tl));
    } else {
        out.push_str("    /* Mode 2 reloads TL in hardware; do not rewrite TH/TL or clear a new TF here. */\n");
    }
    out.push_str("    --timerlab_ticks_left;\n    if (timerlab_ticks_left != 0u) {\n        return;\n    }\n    timerlab_ticks_left = TIMERLAB_REPEATS;\n");
    out.push_str(match policy {
        DeliveryPolicy::CountPending=>"    if (timerlab_pending < 65535u) {\n        ++timerlab_pending;\n    } else {\n        timerlab_delivery_notice = 1u;\n    }\n",
        DeliveryPolicy::Coalesce=>"    if (timerlab_pending != 0u) {\n        timerlab_delivery_notice = 1u;\n    }\n    timerlab_pending = 1u;\n",
    });
    out.push_str("}\n\n/* Protect the entire shared operation, including 16-bit reads and updates. */\nstatic unsigned char timerlab_take_event(void)\n{\n    unsigned char saved_ea;\n    unsigned char available;\n    saved_ea = EA;\n    EA = 0;\n    available = 0u;\n    if (timerlab_pending != 0u) {\n");
    out.push_str(match policy {
        DeliveryPolicy::CountPending => "        --timerlab_pending;\n",
        DeliveryPolicy::Coalesce => "        timerlab_pending = 0u;\n",
    });
    out.push_str("        available = 1u;\n    }\n    EA = saved_ea;\n    return available;\n}\n\nstatic unsigned char timerlab_take_delivery_notice(void)\n{\n    unsigned char saved_ea;\n    unsigned char notice;\n    saved_ea = EA;\n    EA = 0;\n    notice = timerlab_delivery_notice;\n    timerlab_delivery_notice = 0u;\n    EA = saved_ea;\n    return notice;\n}\n\nstatic void timerlab_on_event(void)\n{\n    /* Put bounded application work here. Runs in main, never in the ISR. */\n}\n\nstatic void timerlab_on_delivery_notice(void)\n{\n    /* Handle saturation/coalescing here, e.g. with a board-specific indicator.\n     * Runs in main. One notice can represent several limited deliveries. */\n}\n\nvoid main(void)\n{\n");
    out.push_str(&format!("    timer{n}_init();\n    timerlab_ticks_left = TIMERLAB_REPEATS;\n    timerlab_pending = 0u;\n    timerlab_delivery_notice = 0u;\n    ET{n} = 1;\n    EA = 1;\n    TR{n} = 1;\n    for (;;) {{\n        if (timerlab_take_event() != 0u) {{\n            timerlab_on_event();\n        }}\n        if (timerlab_take_delivery_notice() != 0u) {{\n            timerlab_on_delivery_notice();\n        }}\n    }}\n}}\n"));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use timerlab_core::*;
    fn plan(timer: Timer, divider: u32) -> ValidatedPlan {
        solve_single(
            Request {
                clock: Clock::new(Ratio::integer(12_000_000), divider).unwrap(),
                target: Target::PeriodSeconds(Ratio::new(1, 1000).unwrap()),
                purpose: Purpose::Event,
                timer,
            },
            Behavior::Manual16,
            Rounding::NearestTiesUp,
        )
        .unwrap()
    }
    #[test]
    fn preserves_timer1_when_generating_timer0() {
        let c = classic_c51_initializer(&plan(Timer::T0, 12), true).unwrap();
        assert!(c.contains("TMOD & 0xF0"));
        assert!(c.contains("TH0 = 0xFC"));
        assert!(!c.contains("EA ="));
        assert!(!c.contains("TR0 = 1"));
    }
    #[test]
    fn preserves_timer0_when_generating_timer1() {
        let c = classic_c51_initializer(&plan(Timer::T1, 12), false).unwrap();
        assert!(c.contains("TMOD & 0x0F"));
        assert!(c.contains("| 0x10"));
        assert!(c.contains("TH1 = 0xFC"));
    }
    #[test]
    fn refuses_unmodelled_clock_programming() {
        assert_eq!(
            classic_c51_initializer(&plan(Timer::T0, 1), true),
            Err(Error::Unsupported)
        );
    }
}
