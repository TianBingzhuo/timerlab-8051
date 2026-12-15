use std::cmp::Ordering;
use timerlab_core::split::{Resource, ResourceState, Resources, SplitError, SplitRequest};
use timerlab_core::uart::*;
use timerlab_core::{Clock, Error, Ratio, Rounding, Target};

fn settings() -> UartSettings {
    UartSettings {
        target_baud: Ratio::integer(9600),
        smod: false,
        mode: SerialMode::Mode1EightBit,
        receiver_enabled: false,
        rounding: Rounding::NearestTiesUp,
    }
}
fn request() -> SplitUartRequest {
    SplitUartRequest {
        split: SplitRequest {
            clock: Clock::new(Ratio::integer(11_059_200), 12).unwrap(),
            low: Target::PeriodSeconds(Ratio::new(1, 10_000).unwrap()),
            high: Target::PeriodSeconds(Ratio::new(1, 5000).unwrap()),
            rounding: Rounding::NearestTiesUp,
        },
        uart: settings(),
    }
}
fn resources() -> SplitUartResources {
    SplitUartResources {
        timers: Resources {
            timer0: ResourceState::Available,
            timer1: ResourceState::Available,
        },
        uart: ResourceState::Available,
    }
}

#[test]
fn common_crystal_matches_the_documented_fd_reload_and_separate_lanes() {
    let plan = solve_split_uart(request(), resources()).unwrap();
    assert_eq!((plan.uart().counts(), plan.uart().reload()), (3, 0xfd));
    assert_eq!(plan.uart().actual_baud(), Ratio::integer(9600));
    assert_eq!(plan.uart().error_ppm_magnitude().unwrap(), Ratio::ZERO);
    assert_eq!(
        (plan.split().low().counts(), plan.split().high().counts()),
        (92, 184)
    );
    assert_eq!(plan.request(), request());
    assert_eq!(
        plan.uart().overflow_seconds(),
        Ratio::new(1, 307_200).unwrap()
    );
}

#[test]
fn every_reload_smod_and_serial_mode_matches_an_independent_integer_equation() {
    let clock = Clock::new(Ratio::integer(11_059_200), 12).unwrap();
    for counts in 1u128..=256 {
        for smod in [false, true] {
            for mode in [SerialMode::Mode1EightBit, SerialMode::Mode3NineBit] {
                let baud = Ratio::new(28_800 * if smod { 2 } else { 1 }, counts).unwrap();
                let plan = solve_timer1_baud(
                    clock,
                    UartSettings {
                        target_baud: baud,
                        smod,
                        mode,
                        ..settings()
                    },
                )
                .unwrap();
                assert_eq!(u128::from(plan.counts()), counts);
                assert_eq!(u128::from(plan.reload()) + counts, 256);
                assert_eq!(plan.actual_baud(), baud);
                assert_eq!(plan.error_sign(), Ordering::Equal);
            }
        }
    }
}

#[test]
fn frequency_error_direction_is_not_count_error_and_smod_is_explicit() {
    let clock = Clock::new(Ratio::integer(12_000_000), 12).unwrap();
    let nearest = solve_timer1_baud(clock, settings()).unwrap();
    assert_eq!((nearest.counts(), nearest.reload()), (3, 0xfd));
    assert_eq!(nearest.actual_baud(), Ratio::new(31_250, 3).unwrap());
    assert_eq!(nearest.error_sign(), Ordering::Greater);
    let ceil = solve_timer1_baud(
        clock,
        UartSettings {
            rounding: Rounding::Ceil,
            ..settings()
        },
    )
    .unwrap();
    assert_eq!(ceil.counts(), 4);
    assert_eq!(ceil.error_sign(), Ordering::Less);
    let doubled = solve_timer1_baud(
        clock,
        UartSettings {
            target_baud: Ratio::integer(19_200),
            smod: true,
            ..settings()
        },
    )
    .unwrap();
    assert_eq!(doubled.counts(), nearest.counts());
    assert_eq!(
        doubled.actual_baud(),
        nearest
            .actual_baud()
            .checked_mul(Ratio::integer(2))
            .unwrap()
    );
}

#[test]
fn baud_bounds_are_checked_before_rounding_and_do_not_suggest_repeats() {
    let clock = Clock::new(Ratio::integer(11_059_200), 12).unwrap();
    for target_baud in [
        Ratio::ZERO,
        Ratio::integer(28_801),
        Ratio::new(28_800, 257).unwrap(),
    ] {
        for rounding in [Rounding::Floor, Rounding::Ceil, Rounding::NearestTiesUp] {
            assert_eq!(
                solve_timer1_baud(
                    clock,
                    UartSettings {
                        target_baud,
                        rounding,
                        ..settings()
                    }
                ),
                Err(Error::TargetRange)
            );
        }
    }
    let ties = solve_timer1_baud(
        clock,
        UartSettings {
            target_baud: Ratio::integer(11_520),
            ..settings()
        },
    )
    .unwrap();
    assert_eq!(ties.counts(), 3);
}

#[test]
fn timers_and_uart_each_need_explicit_ownership_and_clock_path_is_restricted() {
    assert_eq!(
        solve_split_uart(request(), SplitUartResources::default()),
        Err(UartError::Split(SplitError::ResourceUnknown(
            Resource::Timer0
        )))
    );
    for (state, error) in [
        (ResourceState::Unknown, UartError::ResourceUnknown),
        (ResourceState::InUse, UartError::ResourceInUse),
    ] {
        assert_eq!(
            solve_split_uart(
                request(),
                SplitUartResources {
                    uart: state,
                    ..resources()
                }
            ),
            Err(error)
        );
    }
    assert_eq!(
        solve_split_uart(
            request(),
            SplitUartResources {
                timers: Resources {
                    timer1: ResourceState::InUse,
                    ..resources().timers
                },
                ..resources()
            }
        ),
        Err(UartError::Split(SplitError::ResourceInUse(
            Resource::Timer1
        )))
    );
    for divider in [1, 6] {
        assert_eq!(
            solve_timer1_baud(
                Clock::new(Ratio::integer(12_000_000), divider).unwrap(),
                settings()
            ),
            Err(Error::Unsupported)
        );
    }
}

#[test]
fn serial_mode_and_receiver_are_explicit_without_automatic_interrupt_enable() {
    assert_eq!(
        (
            SerialMode::Mode1EightBit.number(),
            SerialMode::Mode1EightBit.data_bits()
        ),
        (1, 8)
    );
    assert_eq!(
        (
            SerialMode::Mode3NineBit.number(),
            SerialMode::Mode3NineBit.data_bits()
        ),
        (3, 9)
    );
    assert_eq!(SerialMode::Mode1EightBit.scon(false), 0x40);
    assert_eq!(SerialMode::Mode1EightBit.scon(true), 0x50);
    assert_eq!(SerialMode::Mode3NineBit.scon(false), 0xc0);
    assert_eq!(SerialMode::Mode3NineBit.scon(true), 0xd0);
}
