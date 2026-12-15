use timerlab_codegen::classic_c51_split_initializer;
use timerlab_core::split::*;
use timerlab_core::{Clock, Ratio, Rounding, Target};

#[test]
fn split_initializer_owns_both_resources_and_does_not_start_or_enable_ea() {
    let p = solve_split(
        SplitRequest {
            clock: Clock::new(Ratio::integer(12_000_000), 12).unwrap(),
            low: Target::PeriodSeconds(Ratio::new(1, 10_000).unwrap()),
            high: Target::PeriodSeconds(Ratio::new(1, 5000).unwrap()),
            rounding: Rounding::NearestTiesUp,
        },
        Resources {
            timer0: ResourceState::Available,
            timer1: ResourceState::Available,
        },
    )
    .unwrap();
    for teaching in [false, true] {
        let c = classic_c51_split_initializer(&p, teaching);
        assert!(c.contains("TMOD = 0x33;"));
        assert!(c.contains("TL0 = 0x9C;"));
        assert!(c.contains("TH0 = 0x38;"));
        for bit in ["TR0", "TR1", "ET0", "ET1", "TF0", "TF1"] {
            assert!(c.contains(&format!("{bit} = 0;")));
            assert!(!c.contains(&format!("{bit} = 1;")));
        }
        assert!(!c.contains("EA ="));
        assert!(!c.contains("TL1 =") && !c.contains("TH1 ="));
        assert!(c.find("TR0 = 0;").unwrap() < c.find("TMOD =").unwrap());
        assert!(c.find("TR1 = 0;").unwrap() < c.find("TMOD =").unwrap());
    }
}
