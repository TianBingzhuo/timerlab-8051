use timerlab_core::split::*;
use timerlab_core::{Clock, Error, Ratio, Rounding, Target};

fn available() -> Resources {
    Resources {
        timer0: ResourceState::Available,
        timer1: ResourceState::Available,
    }
}
fn request(low: Ratio, high: Ratio) -> SplitRequest {
    SplitRequest {
        clock: Clock::new(Ratio::integer(12_000_000), 12).unwrap(),
        low: Target::PeriodSeconds(low),
        high: Target::PeriodSeconds(high),
        rounding: Rounding::NearestTiesUp,
    }
}

#[test]
fn independent_lanes_are_manual_8_bit_with_distinct_resources() {
    let p = solve_split(
        request(Ratio::new(1, 10_000).unwrap(), Ratio::new(1, 5000).unwrap()),
        available(),
    )
    .unwrap();
    assert_eq!((p.low().counts(), p.low().reload()), (100, 0x9c));
    assert_eq!((p.high().counts(), p.high().reload()), (200, 0x38));
    assert_eq!(
        p.low().intervals().first_seconds,
        Ratio::new(1, 10_000).unwrap()
    );
    assert_eq!(
        p.high().intervals().nominal_reloaded_seconds,
        Ratio::new(1, 5000).unwrap()
    );
    for lane in [p.low(), p.high()] {
        assert_eq!(
            lane.intervals().following_without_software_reload_seconds,
            Ratio::new(256, 1_000_000).unwrap()
        );
    }
    assert_eq!(
        (
            Lane::Low.register(),
            Lane::Low.run_bit(),
            Lane::Low.overflow_bit(),
            Lane::Low.enable_bit(),
            Lane::Low.c51_interrupt()
        ),
        ("TL0", "TR0", "TF0", "ET0", 1)
    );
    assert_eq!(
        (
            Lane::High.register(),
            Lane::High.run_bit(),
            Lane::High.overflow_bit(),
            Lane::High.enable_bit(),
            Lane::High.c51_interrupt()
        ),
        ("TH0", "TR1", "TF1", "ET1", 3)
    );
}

#[test]
fn every_reload_and_both_lanes_match_an_independent_integer_reference() {
    let clock = Clock::new(Ratio::integer(12_000_000), 12).unwrap();
    for low in 0..=u8::MAX {
        for high in [0, 1, 0x38, 0x9c, 254, 255] {
            let values = inspect_split(clock, low, high).unwrap();
            for (value, register) in values.into_iter().zip([low, high]) {
                assert_eq!(
                    value.first_seconds,
                    Ratio::new(u128::from(256u16 - u16::from(register)), 1_000_000).unwrap()
                );
                assert_eq!(
                    value.following_without_software_reload_seconds,
                    Ratio::new(256, 1_000_000).unwrap()
                );
                assert_eq!(value.nominal_reloaded_seconds, value.first_seconds);
            }
        }
    }
    for counts in 1..=256u32 {
        let p = solve_split(
            request(
                Ratio::new(u128::from(counts), 1_000_000).unwrap(),
                Ratio::new(257 - u128::from(counts), 1_000_000).unwrap(),
            ),
            available(),
        )
        .unwrap();
        assert_eq!(p.low().counts(), counts);
        assert_eq!(u32::from(p.low().reload()) + counts, 256);
        assert_eq!(p.high().counts(), 257 - counts);
    }
}

#[test]
fn occupied_or_unknown_resources_cannot_authorize_a_plan() {
    let r = request(Ratio::new(1, 10_000).unwrap(), Ratio::new(1, 5000).unwrap());
    for (resource, slot) in [(Resource::Timer0, true), (Resource::Timer1, false)] {
        for (state, error) in [
            (
                ResourceState::Unknown,
                SplitError::ResourceUnknown(resource),
            ),
            (ResourceState::InUse, SplitError::ResourceInUse(resource)),
        ] {
            let mut resources = available();
            if slot {
                resources.timer0 = state;
            } else {
                resources.timer1 = state;
            }
            assert_eq!(solve_split(r, resources), Err(error));
        }
    }
}

#[test]
fn bounds_apply_before_rounding_even_when_a_byte_would_fit() {
    for rounding in [Rounding::Floor, Rounding::Ceil, Rounding::NearestTiesUp] {
        for low in [
            Ratio::ZERO,
            Ratio::new(9, 10_000_000).unwrap(),
            Ratio::new(2561, 10_000_000).unwrap(),
        ] {
            let mut r = request(low, Ratio::new(1, 5000).unwrap());
            r.rounding = rounding;
            assert_eq!(
                solve_split(r, available()),
                Err(SplitError::Calculation(Error::TargetRange))
            );
        }
    }
}

#[test]
fn ties_round_up_and_frequency_error_has_its_own_direction() {
    let mut r = request(
        Ratio::new(201, 2_000_000).unwrap(),
        Ratio::new(1, 5000).unwrap(),
    );
    let p = solve_split(r, available()).unwrap();
    assert_eq!(p.low().counts(), 101);
    assert_eq!(p.low().error_sign(), std::cmp::Ordering::Greater);
    r.rounding = Rounding::Floor;
    r.high = Target::FrequencyHz(Ratio::new(2_000_000, 201).unwrap());
    let p = solve_split(r, available()).unwrap();
    assert_eq!(p.high().counts(), 100);
    assert_eq!(p.high().error_sign(), std::cmp::Ordering::Greater);
    assert_eq!(p.low().error_sign(), std::cmp::Ordering::Less);
    assert_eq!(
        p.high().error_ppm_magnitude().unwrap(),
        Ratio::integer(5000)
    );
}

#[test]
fn non_classic_clock_is_rejected_in_both_solve_and_inspection() {
    for divider in [1, 6] {
        let mut r = request(Ratio::new(1, 10_000).unwrap(), Ratio::new(1, 5000).unwrap());
        r.clock = Clock::new(Ratio::integer(12_000_000), divider).unwrap();
        assert_eq!(
            solve_split(r, available()),
            Err(SplitError::Calculation(Error::Unsupported))
        );
        assert_eq!(inspect_split(r.clock, 0x9c, 0x38), Err(Error::Unsupported));
    }
}
