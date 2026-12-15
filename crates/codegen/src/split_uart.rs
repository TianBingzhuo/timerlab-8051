//! Timer0 split Mode3 plus a separately owned Timer1 Mode2 UART baud clock.
use crate::{split::append_lane, DeliveryPolicy};
use timerlab_core::uart::SplitUartPlan;

fn header(plan: &SplitUartPlan, full: bool) -> String {
    let uart = plan.uart();
    let settings = uart.settings();
    format!(
        "/* TimerLab CLASSIC 8051 /12 Timer0 Mode3 + Timer1 UART baud clock; Keil C51 REG51.H.\n * Own both timers, vectors 1/3, UART, PCON.SMOD, SCON and RXD/TXD pins.\n * UART serial Mode {} ({} data bits); SMOD={}; REN={}.\n * Target baud: {}; nominal actual baud: {}; TH1/TL1 reload: 0x{:02X}.\n * TH0 owns TR1/TF1/ET1/vector 3. TR1 does NOT gate the Timer1 baud clock.\n * Gate the baud clock with Timer1 Mode3/Mode2, using UART stop/start below.\n * UART interrupts stay disabled (ES=0); no SBUF access, transmit or receive driver.\n * Mode3 ninth-bit data policy and polling/queues are the caller's application work.\n * {}\n * Crystal tolerance, interrupt/reload delay and hardware event loss are NOT compensated.\n * RXD/TXD pin latches are released high; electrical interface and routing remain unverified.\n */\n#include <REG51.H>\n\n",
        settings.mode.number(), settings.mode.data_bits(), u8::from(settings.smod), u8::from(settings.receiver_enabled),
        settings.target_baud, uart.actual_baud(), uart.reload(),
        if full { "Full dual-event example starts baud clock and both lanes; phases are NOT aligned." }
        else { "Initialization only: both lanes and the baud clock stay stopped; EA unchanged." }
    )
}

fn append_initialization(out: &mut String, plan: &SplitUartPlan, teaching: bool, full: bool) {
    out.push_str("void timerlab_uart_stop(void)\n{\n    TMOD = (unsigned char)((TMOD & 0x0Fu) | 0x30u);\n}\n\nvoid timerlab_uart_start(void)\n{\n    TMOD = (unsigned char)((TMOD & 0x0Fu) | 0x20u);\n}\n\n");
    out.push_str(if full {
        "static void timerlab_split_uart_init(void)\n{\n"
    } else {
        "void timerlab_split_uart_init(void)\n{\n"
    });
    out.push_str("    TR0 = 0;\n    TR1 = 0;\n    ET0 = 0;\n    ET1 = 0;\n    ES = 0;\n    TMOD = 0x33;\n    timerlab_uart_stop();\n");
    if teaching {
        out.push_str("    /* Load while both lanes and Timer1 are held. Equal TL1/TH1 avoids a different first baud interval. */\n");
    }
    out.push_str(&format!(
        "    TL0 = 0x{:02X};\n    TH0 = 0x{:02X};\n    TL1 = 0x{:02X};\n    TH1 = 0x{:02X};\n    PCON = (unsigned char)((PCON & 0x7Fu) | 0x{:02X}u);\n    SCON = 0x{:02X};\n    RXD = 1;\n    TXD = 1;\n    TF0 = 0;\n    TF1 = 0;\n}}\n\n",
        plan.split().low().reload(), plan.split().high().reload(), plan.uart().reload(), plan.uart().reload(),
        if plan.uart().settings().smod { 0x80 } else { 0 },
        plan.uart().settings().mode.scon(plan.uart().settings().receiver_enabled),
    ));
}

/// A stopped initializer with explicit baud start/stop helpers. No EA enable,
/// SBUF access or live firmware/resource detection is inferred from the plan.
pub fn classic_c51_split_uart_initializer(plan: &SplitUartPlan, teaching: bool) -> String {
    let mut out = header(plan, false);
    append_initialization(&mut out, plan, teaching, false);
    out
}

/// Full dual-event example with independently chosen software delivery policies.
/// Timer1 auto-reload supplies only the baud clock; UART data I/O is application work.
pub fn classic_c51_split_uart_event_example(
    plan: &SplitUartPlan,
    low_policy: DeliveryPolicy,
    high_policy: DeliveryPolicy,
    teaching: bool,
) -> String {
    let mut out = header(plan, true);
    out.push_str(
        "typedef char timerlab_uint16_required[(sizeof(unsigned int) == 2) ? 1 : -1];\n\n",
    );
    append_initialization(&mut out, plan, teaching, true);
    append_lane(&mut out, plan.split().low(), low_policy, teaching);
    append_lane(&mut out, plan.split().high(), high_policy, teaching);
    out.push_str("void main(void)\n{\n    EA = 0;\n    timerlab_split_uart_init();\n    timerlab_low_pending = 0u;\n    timerlab_high_pending = 0u;\n    timerlab_low_notice = 0u;\n    timerlab_high_notice = 0u;\n    timerlab_uart_start();\n    ET0 = 1;\n    ET1 = 1;\n    TR0 = 1;\n    TR1 = 1;\n    EA = 1;\n    for (;;) {\n        if (timerlab_low_take_event() != 0u) { timerlab_low_on_event(); }\n        if (timerlab_high_take_event() != 0u) { timerlab_high_on_event(); }\n        if (timerlab_low_take_notice() != 0u) { timerlab_low_on_notice(); }\n        if (timerlab_high_take_notice() != 0u) { timerlab_high_on_notice(); }\n        /* Add bounded polled UART work here. ES remains 0; do not reuse interrupt 3 for Timer1. */\n    }\n}\n");
    out
}
