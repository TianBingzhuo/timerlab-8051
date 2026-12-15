use timerlab_codegen::{classic_c51_event_example, DeliveryPolicy};
use timerlab_core::*;

fn plan(timer: Timer, mode: Behavior, counts: u32) -> ValidatedPlan {
    solve_single(
        Request {
            clock: Clock::new(Ratio::integer(12_000_000), 12).unwrap(),
            target: Target::PeriodSeconds(Ratio::new(counts.into(), 1_000_000).unwrap()),
            purpose: Purpose::Event,
            timer,
        },
        mode,
        Rounding::NearestTiesUp,
    )
    .unwrap()
}

fn function<'a>(code: &'a str, name: &str) -> &'a str {
    let body = &code[code.find(name).unwrap()..];
    &body[..body.find("\n}\n").unwrap() + 3]
}

#[test]
fn every_timer_mode_policy_and_count_boundary_has_correct_reload_contract() {
    for (timer, n, vector) in [(Timer::T0, 0, 1), (Timer::T1, 1, 3)] {
        for mode in [Behavior::Manual13, Behavior::Manual16, Behavior::Auto8] {
            for counts in [1, mode.capacity()] {
                for policy in [DeliveryPolicy::CountPending, DeliveryPolicy::Coalesce] {
                    let p = plan(timer, mode, counts);
                    let c = classic_c51_event_example(&p, policy, true).unwrap();
                    let isr = function(&c, &format!("void timerlab_timer{n}_isr"));
                    assert!(isr.contains(&format!("interrupt {vector}")));
                    let r = p.registers();
                    assert!(c.contains(&format!("TH{n} = 0x{:02X};", r.th)));
                    assert!(c.contains(&format!("TL{n} = 0x{:02X};", r.tl)));
                    if mode.manual_reload() {
                        let stop = isr.find(&format!("TR{n} = 0;")).unwrap();
                        let high = isr.find(&format!("TH{n} =")).unwrap();
                        let low = isr.find(&format!("TL{n} =")).unwrap();
                        let restart = isr.find(&format!("TR{n} = 1;")).unwrap();
                        assert!(stop < high && high < low && low < restart);
                    } else {
                        for register in ["TH", "TL", "TF", "TR"] {
                            assert!(!isr.contains(&format!("{register}{n} =")));
                        }
                    }
                    assert!(!isr.contains("timerlab_on_event("));
                    assert!(!isr.contains("EA ="));
                    assert!(c.is_ascii());
                }
            }
        }
    }
}

#[test]
fn critical_sections_restore_ea_after_every_shared_access() {
    for policy in [DeliveryPolicy::CountPending, DeliveryPolicy::Coalesce] {
        let c =
            classic_c51_event_example(&plan(Timer::T0, Behavior::Manual16, 1000), policy, false)
                .unwrap();
        for (name, shared) in [
            (
                "static unsigned char timerlab_take_event",
                "timerlab_pending",
            ),
            (
                "static unsigned char timerlab_take_delivery_notice",
                "timerlab_delivery_notice",
            ),
        ] {
            let f = function(&c, name);
            let save = f.find("saved_ea = EA;").unwrap();
            let disable = f.find("EA = 0;").unwrap();
            let first = f.find(shared).unwrap();
            let last = f.rfind(shared).unwrap();
            let restore = f.find("EA = saved_ea;").unwrap();
            assert!(save < disable && disable < first && last < restore);
            assert!(!f.contains("EA = 1;"));
        }
    }
}

#[test]
fn counted_saturation_and_intentional_coalescing_remain_distinct() {
    let p = plan(Timer::T1, Behavior::Auto8, 200);
    let counted = classic_c51_event_example(&p, DeliveryPolicy::CountPending, false).unwrap();
    let merged = classic_c51_event_example(&p, DeliveryPolicy::Coalesce, false).unwrap();
    assert!(counted.contains("volatile unsigned int timerlab_pending"));
    assert!(counted.contains("if (timerlab_pending < 65535u)"));
    assert!(counted.contains("--timerlab_pending;"));
    assert!(merged.contains("volatile unsigned char timerlab_pending"));
    assert!(!merged.contains("++timerlab_pending"));
    assert!(!merged.contains("--timerlab_pending"));
    for c in [counted, merged] {
        let isr = function(&c, "void timerlab_timer1_isr");
        assert!(isr.contains("timerlab_delivery_notice = 1u;"));
        assert!(!isr.contains("timerlab_delivery_notice = 0u;"));
        assert!(c.contains("without a software notice"));
        assert!(c.contains("No absolute losslessness"));
    }
}

#[test]
fn accumulation_count_is_initialized_before_enable_and_rearmed_in_isr() {
    let mut request = plan(Timer::T0, Behavior::Manual16, 1000).request().clone();
    request.target = Target::PeriodSeconds(Ratio::ONE);
    let p = recommend(
        request,
        Search {
            max_repeats: 100,
            include_mode0: false,
        },
    )
    .unwrap()
    .plans
    .remove(0);
    assert!(p.repeats() > 1);
    let c = classic_c51_event_example(&p, DeliveryPolicy::CountPending, true).unwrap();
    assert!(c.contains(&format!("#define TIMERLAB_REPEATS {}u", p.repeats())));
    assert_eq!(
        c.matches("timerlab_ticks_left = TIMERLAB_REPEATS;").count(),
        2
    );
    let isr = function(&c, "void timerlab_timer0_isr");
    assert!(
        isr.find("if (timerlab_ticks_left != 0u)").unwrap()
            < isr.find("++timerlab_pending;").unwrap()
    );
    let main = function(&c, "void main(void)");
    assert!(
        main.find("timerlab_ticks_left = TIMERLAB_REPEATS;")
            .unwrap()
            < main.find("ET0 = 1;").unwrap()
    );
    assert!(main.find("ET0 = 1;").unwrap() < main.find("TR0 = 1;").unwrap());
}

#[test]
fn square_wave_and_nonclassic_clock_cannot_be_exported_as_event_example() {
    for policy in [DeliveryPolicy::CountPending, DeliveryPolicy::Coalesce] {
        let mut request = plan(Timer::T0, Behavior::Manual16, 1000).request().clone();
        request.purpose = Purpose::SquareWave;
        let p = solve_single(request.clone(), Behavior::Manual16, Rounding::Floor).unwrap();
        assert_eq!(
            classic_c51_event_example(&p, policy, true),
            Err(Error::Unsupported)
        );
        request.purpose = Purpose::Event;
        request.clock = Clock::new(Ratio::integer(12_000_000), 1).unwrap();
        let p = solve_single(request, Behavior::Manual16, Rounding::Floor).unwrap();
        assert_eq!(
            classic_c51_event_example(&p, policy, true),
            Err(Error::Unsupported)
        );
    }
}
