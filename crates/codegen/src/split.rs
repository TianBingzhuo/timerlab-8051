use crate::DeliveryPolicy;
use timerlab_core::split::{Lane, LanePlan, SplitPlan};

/// Consumes only a validated exclusive Timer0/Timer1 classic /12 split plan.
/// No start/EA/interrupt enable/ISR is inferred from the nominal lane intervals.
pub fn classic_c51_split_initializer(plan: &SplitPlan, teaching: bool) -> String {
    let mut out = format!(
        "/* TimerLab CLASSIC 8051 /12 Timer0 Mode3; Keil C51 REG51.H.\n * TL0 and TH0 are separate manually reloaded 8-bit timers.\n * Own Timer0 and Timer1 resources exclusively, including UART baud generation.\n * TL0 uses TR0/TF0/ET0 and interrupt 1; TH0 uses TR1/TF1/ET1 and interrupt 3.\n * Timer1 itself is halted in its Mode3; TL1/TH1 contents are preserved.\n * Nominal clock: {} Hz; TL0 counts: {}; TH0 counts: {}.\n * Initialization only: both lanes stopped, interrupts disabled, EA unchanged.\n * No automatic reload, ISR, accumulation or phase alignment is implemented.\n * Crystal tolerance and software reload/ISR latency are NOT compensated.\n */\n#include <REG51.H>\n\nvoid timerlab_split_init(void)\n{{\n",
        plan.request().clock.hz(), plan.low().counts(), plan.high().counts()
    );
    out.push_str("    TR0 = 0;\n    TR1 = 0;\n    ET0 = 0;\n    ET1 = 0;\n");
    if teaching {
        out.push_str("    /* GATE0=C/T0=0; Timer0 split mode and Timer1 hold-count mode.\n     * This intentionally owns both TMOD nibbles; do not combine with UART Timer1. */\n");
    }
    out.push_str(&format!(
        "    TMOD = 0x33;\n    TL0 = 0x{:02X};\n    TH0 = 0x{:02X};\n    TF0 = 0;\n    TF1 = 0;\n}}\n",
        plan.low().reload(), plan.high().reload()
    ));
    out
}

/// Standalone dual-event example with explicit, independent delivery policies.
/// Both resources/vectors are exclusive. Main-only consumers restore prior EA.
/// This does not compensate reload latency or promise synchronized/lossless events.
pub fn classic_c51_split_event_example(
    plan: &SplitPlan,
    low_policy: DeliveryPolicy,
    high_policy: DeliveryPolicy,
    teaching: bool,
) -> String {
    let mut out = format!(
        "/* TimerLab CLASSIC 8051 /12 Mode3 dual EVENT example; Keil C51 REG51.H.\n * Own both timers, vectors 1 and 3 and all timerlab_* state exclusively.\n * Ordinary Timer1 is halted; no concurrent Timer1 UART baud use.\n * Each ISR stops/reloads/restarts ONLY its own 8-bit lane.\n * Nominal TL0 period: {} s; TH0 period: {} s.\n * Crystal tolerance, ISR/reload dead time and priority delays are NOT compensated.\n * Hardware flags can merge overflows before service without a software notice.\n * Delivery notices report software saturation/merging, NOT a hardware loss count.\n * Consumers are MAIN-ONLY, non-reentrant; they restore the previous EA state.\n * Main enables EA and starts lanes sequentially; phases are NOT aligned.\n * No software accumulation, precise square wave or schedulability guarantee.\n */\n#include <REG51.H>\n\ntypedef char timerlab_uint16_required[(sizeof(unsigned int) == 2) ? 1 : -1];\n\n",
        plan.low().intervals().nominal_reloaded_seconds,
        plan.high().intervals().nominal_reloaded_seconds,
    );
    // Keep the published initialization-only API/bytes unchanged; this standalone
    // example supplies its own declaration to avoid its initializer-only heading.
    out.push_str("static void timerlab_split_init(void)\n{\n    TR0 = 0;\n    TR1 = 0;\n    ET0 = 0;\n    ET1 = 0;\n    TMOD = 0x33;\n");
    out.push_str(&format!(
        "    TL0 = 0x{:02X};\n    TH0 = 0x{:02X};\n    TF0 = 0;\n    TF1 = 0;\n}}\n\n",
        plan.low().reload(),
        plan.high().reload()
    ));
    for (lane, policy) in [(plan.low(), low_policy), (plan.high(), high_policy)] {
        append_lane(&mut out, lane, policy, teaching);
    }
    out.push_str("void main(void)\n{\n    EA = 0;\n    timerlab_split_init();\n    timerlab_low_pending = 0u;\n    timerlab_high_pending = 0u;\n    timerlab_low_notice = 0u;\n    timerlab_high_notice = 0u;\n    ET0 = 1;\n    ET1 = 1;\n    TR0 = 1;\n    TR1 = 1;\n    EA = 1;\n    for (;;) {\n        if (timerlab_low_take_event() != 0u) { timerlab_low_on_event(); }\n        if (timerlab_high_take_event() != 0u) { timerlab_high_on_event(); }\n        if (timerlab_low_take_notice() != 0u) { timerlab_low_on_notice(); }\n        if (timerlab_high_take_notice() != 0u) { timerlab_high_on_notice(); }\n    }\n}\n");
    out
}

pub(super) fn append_lane(
    out: &mut String,
    plan: &LanePlan,
    policy: DeliveryPolicy,
    teaching: bool,
) {
    let lane = plan.lane();
    let prefix = match lane {
        Lane::Low => "timerlab_low",
        Lane::High => "timerlab_high",
    };
    let (width, note, enqueue, take) = match policy {
        DeliveryPolicy::CountPending => (
            "unsigned int", "COUNT_PENDING: saturates at 65535; extra events are dropped and set notice.",
            format!("    if ({prefix}_pending < 65535u) {{\n        ++{prefix}_pending;\n    }} else {{\n        {prefix}_notice = 1u;\n    }}\n"),
            format!("        --{prefix}_pending;\n"),
        ),
        DeliveryPolicy::Coalesce => (
            "unsigned char", "COALESCE: one pending flag; extra events merge and set notice.",
            format!("    if ({prefix}_pending != 0u) {{ {prefix}_notice = 1u; }}\n    {prefix}_pending = 1u;\n"),
            format!("        {prefix}_pending = 0u;\n"),
        ),
    };
    out.push_str(&format!("/* {}: {note} */\nstatic volatile {width} {prefix}_pending;\nstatic volatile unsigned char {prefix}_notice;\n\nvoid {prefix}_isr(void) interrupt {}\n{{\n",lane.register(),lane.c51_interrupt()));
    if teaching {
        out.push_str("    /* Stop before reload. The other lane continues; elapsed ISR time is not recovered. */\n");
    }
    out.push_str(&format!(
        "    {} = 0;\n    {} = 0x{:02X};\n    {} = 0;\n    {} = 1;\n{enqueue}}}\n\n",
        lane.run_bit(),
        lane.register(),
        plan.reload(),
        lane.overflow_bit(),
        lane.run_bit()
    ));
    out.push_str(&format!("static unsigned char {prefix}_take_event(void)\n{{\n    unsigned char saved_ea;\n    unsigned char available;\n    saved_ea = EA;\n    EA = 0;\n    available = 0u;\n    if ({prefix}_pending != 0u) {{\n{take}        available = 1u;\n    }}\n    EA = saved_ea;\n    return available;\n}}\n\nstatic unsigned char {prefix}_take_notice(void)\n{{\n    unsigned char saved_ea;\n    unsigned char notice;\n    saved_ea = EA;\n    EA = 0;\n    notice = {prefix}_notice;\n    {prefix}_notice = 0u;\n    EA = saved_ea;\n    return notice;\n}}\n\nstatic void {prefix}_on_event(void)\n{{\n    /* Add bounded application work. Called in main, never in an ISR. */\n}}\n\nstatic void {prefix}_on_notice(void)\n{{\n    /* Handle software saturation/merging in main; one notice can cover many events. */\n}}\n\n"));
}
