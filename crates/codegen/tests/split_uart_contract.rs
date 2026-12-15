use timerlab_codegen::*;
use timerlab_core::split::{ResourceState, Resources, SplitRequest};
use timerlab_core::uart::*;
use timerlab_core::{Clock, Ratio, Rounding, Target};

fn plan(mode: SerialMode, smod: bool, receiver_enabled: bool) -> SplitUartPlan {
    solve_split_uart(
        SplitUartRequest {
            split: SplitRequest {
                clock: Clock::new(Ratio::integer(11_059_200), 12).unwrap(),
                low: Target::PeriodSeconds(Ratio::new(1, 10_000).unwrap()),
                high: Target::PeriodSeconds(Ratio::new(1, 5000).unwrap()),
                rounding: Rounding::NearestTiesUp,
            },
            uart: UartSettings {
                target_baud: Ratio::integer(if smod { 19_200 } else { 9600 }),
                smod,
                mode,
                receiver_enabled,
                rounding: Rounding::NearestTiesUp,
            },
        },
        SplitUartResources {
            timers: Resources {
                timer0: ResourceState::Available,
                timer1: ResourceState::Available,
            },
            uart: ResourceState::Available,
        },
    )
    .unwrap()
}

#[test]
fn initializer_holds_the_baud_clock_and_uses_separate_mode_helpers_without_uart_io() {
    let code =
        classic_c51_split_uart_initializer(&plan(SerialMode::Mode1EightBit, false, false), true);
    let stop = code
        .split("void timerlab_uart_stop(void)")
        .nth(1)
        .unwrap()
        .split("void timerlab_uart_start(void)")
        .next()
        .unwrap();
    let start = code
        .split("void timerlab_uart_start(void)")
        .nth(1)
        .unwrap()
        .split("void timerlab_split_uart_init(void)")
        .next()
        .unwrap();
    assert!(stop.contains("0x30u") && start.contains("0x20u"));
    assert!(!stop.contains("TR1 =") && !start.contains("TR1 ="));
    assert!(code.contains("TL1 = 0xFD;") && code.contains("TH1 = 0xFD;"));
    assert!(code.contains("TMOD = 0x33;") && code.contains("SCON = 0x40;"));
    assert!(code.find("timerlab_uart_stop();").unwrap() < code.find("TL1 = 0xFD;").unwrap());
    assert!(
        !code.contains("EA =")
            && !code.contains("ES = 1")
            && !code.contains("SBUF =")
            && !code.contains("TR1 = 1;")
    );
    assert!(code.contains("RXD = 1;") && code.contains("TXD = 1;"));
}

#[test]
fn mode_smod_receiver_and_comments_are_explicit_for_every_configuration() {
    for mode in [SerialMode::Mode1EightBit, SerialMode::Mode3NineBit] {
        for smod in [false, true] {
            for receiver in [false, true] {
                for teaching in [false, true] {
                    let code =
                        classic_c51_split_uart_initializer(&plan(mode, smod, receiver), teaching);
                    assert!(code.contains(&format!("SCON = 0x{:02X};", mode.scon(receiver))));
                    assert!(code.contains(&format!(
                        "(PCON & 0x7Fu) | 0x{:02X}u",
                        if smod { 0x80 } else { 0 }
                    )));
                    assert!(code.contains("ES = 0;"));
                    assert_eq!(code.contains("Equal TL1/TH1"), teaching);
                }
            }
        }
    }
}

#[test]
fn full_event_lanes_do_not_gate_or_reload_timer1_baud_generation() {
    for low in [DeliveryPolicy::CountPending, DeliveryPolicy::Coalesce] {
        for high in [DeliveryPolicy::CountPending, DeliveryPolicy::Coalesce] {
            let code = classic_c51_split_uart_event_example(
                &plan(SerialMode::Mode3NineBit, true, true),
                low,
                high,
                false,
            );
            assert!(code.contains("interrupt 1") && code.contains("interrupt 3"));
            assert!(!code.contains("interrupt 4") && !code.contains("ES = 1"));
            let before_main = code
                .split("void timerlab_low_isr")
                .nth(1)
                .unwrap()
                .split("void main(void)")
                .next()
                .unwrap();
            assert!(
                !before_main.contains("TL1 =")
                    && !before_main.contains("TH1 =")
                    && !before_main.contains("TMOD =")
                    && !before_main.contains("SCON =")
                    && !before_main.contains("PCON =")
            );
            let main = code.split("void main(void)").nth(1).unwrap();
            assert!(main.find("timerlab_uart_start();").unwrap() < main.find("TR1 = 1;").unwrap());
        }
    }
}
