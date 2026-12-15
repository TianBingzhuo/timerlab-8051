use timerlab_codegen::{classic_c51_split_event_example, DeliveryPolicy};
use timerlab_core::split::{solve_split, ResourceState, Resources, SplitRequest};
use timerlab_core::{Clock, Ratio, Rounding, Target};
fn source(low: DeliveryPolicy, high: DeliveryPolicy, teaching: bool) -> String {
    let p = solve_split(
        SplitRequest {
            clock: Clock::new(Ratio::integer(12_000_000), 12).unwrap(),
            low: Target::PeriodSeconds(Ratio::new(1, 10000).unwrap()),
            high: Target::PeriodSeconds(Ratio::new(1, 5000).unwrap()),
            rounding: Rounding::NearestTiesUp,
        },
        Resources {
            timer0: ResourceState::Available,
            timer1: ResourceState::Available,
        },
    )
    .unwrap();
    classic_c51_split_event_example(&p, low, high, teaching)
}
#[test]
fn each_vector_reloads_only_its_own_register_and_software_state() {
    for low in [DeliveryPolicy::CountPending, DeliveryPolicy::Coalesce] {
        for high in [DeliveryPolicy::CountPending, DeliveryPolicy::Coalesce] {
            for teaching in [false, true] {
                let c = source(low, high, teaching);
                for (lane, other, reg, other_reg, run, other_run, vector, reload) in [
                    ("low", "high", "TL0", "TH0", "TR0", "TR1", 1, "9C"),
                    ("high", "low", "TH0", "TL0", "TR1", "TR0", 3, "38"),
                ] {
                    let body = c
                        .split(&format!(
                            "void timerlab_{lane}_isr(void) interrupt {vector}\n{{"
                        ))
                        .nth(1)
                        .unwrap()
                        .split(&format!("static unsigned char timerlab_{lane}_take_event"))
                        .next()
                        .unwrap();
                    assert!(body.contains(&format!("{reg} = 0x{reload};")));
                    assert!(
                        body.contains(&format!("{run} = 0;"))
                            && body.contains(&format!("{run} = 1;"))
                    );
                    assert!(
                        !body.contains(&format!("{other_reg} ="))
                            && !body.contains(&format!("{other_run} ="))
                    );
                    assert!(!body.contains(&format!("timerlab_{other}_")));
                }
                assert!(!c.contains("TL1 =") && !c.contains("TH1 ="));
                assert!(c.contains("TMOD = 0x33;"));
            }
        }
    }
}
#[test]
fn startup_initializes_both_event_channels_before_enabling_interrupts() {
    let c = source(DeliveryPolicy::CountPending, DeliveryPolicy::Coalesce, true);
    let main = c.split("void main(void)").nth(1).unwrap();
    let enabled = main.find("EA = 1;").unwrap();
    for expected in [
        "EA = 0;",
        "timerlab_split_init();",
        "timerlab_low_pending = 0u;",
        "timerlab_high_pending = 0u;",
        "timerlab_low_notice = 0u;",
        "timerlab_high_notice = 0u;",
        "ET0 = 1;",
        "ET1 = 1;",
        "TR0 = 1;",
        "TR1 = 1;",
    ] {
        assert!(main.find(expected).unwrap() < enabled);
    }
    for lane in ["low", "high"] {
        for helper in ["take_event", "take_notice"] {
            let body = c
                .split(&format!(
                    "static unsigned char timerlab_{lane}_{helper}(void)"
                ))
                .nth(1)
                .unwrap()
                .split("\n}\n")
                .next()
                .unwrap();
            assert!(body.find("saved_ea = EA;").unwrap() < body.find("EA = 0;").unwrap());
            assert!(body.contains("EA = saved_ea;") && !body.contains("EA = 1;"));
        }
    }
    assert!(c.contains("phases are NOT aligned") && c.contains("NOT compensated"));
}
