use crate::{Error, Ratio};
use num_bigint::BigUint;
use std::cmp::Ordering;

/// Behavior, not a chip-independent mode-number table. These three are CLASSIC 8051 only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Behavior {
    Manual16,
    Auto8,
    Manual13,
}
impl Behavior {
    pub const fn capacity(self) -> u32 {
        match self {
            Self::Manual13 => 8192,
            Self::Manual16 => 65536,
            Self::Auto8 => 256,
        }
    }
    pub const fn classic_mode(self) -> u8 {
        match self {
            Self::Manual13 => 0,
            Self::Manual16 => 1,
            Self::Auto8 => 2,
        }
    }
    pub const fn manual_reload(self) -> bool {
        !matches!(self, Self::Auto8)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Timer {
    T0,
    T1,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    PeriodSeconds(Ratio),
    FrequencyHz(Ratio),
}
impl Target {
    pub fn value(self) -> Ratio {
        match self {
            Self::PeriodSeconds(v) | Self::FrequencyHz(v) => v,
        }
    }
    pub fn period(self) -> Result<Ratio, Error> {
        match self {
            Self::PeriodSeconds(v) => Ok(v),
            Self::FrequencyHz(v) => Ratio::ONE.checked_div(v),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Event,
    SquareWave,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rounding {
    Floor,
    Ceil,
    NearestTiesUp,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    hz: Ratio,
    divider: u32,
}
impl Clock {
    /// A generic nominal counter clock. Non-/12 clocks do not certify any MCU SFR programming.
    pub fn new(hz: Ratio, divider: u32) -> Result<Self, Error> {
        if hz < Ratio::ONE || hz > Ratio::integer(1_000_000_000) {
            return Err(Error::ClockRange);
        }
        if !matches!(divider, 1 | 6 | 12) {
            return Err(Error::InvalidDivider);
        }
        Ok(Self { hz, divider })
    }
    pub const fn hz(self) -> Ratio {
        self.hz
    }
    pub const fn divider(self) -> u32 {
        self.divider
    }
    pub fn tick_seconds(self) -> Result<Ratio, Error> {
        Ratio::integer(self.divider as u128).checked_div(self.hz)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub clock: Clock,
    pub target: Target,
    pub purpose: Purpose,
    pub timer: Timer,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Registers {
    pub th: u8,
    pub tl: u8,
}
/// Private fields bind input, model, register encoding and exact results into one immutable plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidatedPlan {
    request: Request,
    behavior: Behavior,
    counts: u32,
    repeats: u32,
    registers: Registers,
    first_tick_seconds: Ratio,
    tick_seconds: Ratio,
    actual_period: Ratio,
    signed_error: Ordering,
    error_magnitude: Ratio,
    relative_error: Ratio,
}
impl ValidatedPlan {
    pub fn request(&self) -> &Request {
        &self.request
    }
    pub const fn behavior(&self) -> Behavior {
        self.behavior
    }
    pub const fn counts(&self) -> u32 {
        self.counts
    }
    pub const fn repeats(&self) -> u32 {
        self.repeats
    }
    pub const fn registers(&self) -> Registers {
        self.registers
    }
    pub const fn first_tick_seconds(&self) -> Ratio {
        self.first_tick_seconds
    }
    pub const fn nominal_reload_interval_seconds(&self) -> Ratio {
        self.tick_seconds
    }
    pub const fn actual_period_seconds(&self) -> Ratio {
        self.actual_period
    }
    pub fn actual_frequency_hz(&self) -> Result<Ratio, Error> {
        Ratio::ONE.checked_div(self.actual_period)
    }
    pub const fn error_magnitude(&self) -> Ratio {
        self.error_magnitude
    }
    pub const fn error_sign(&self) -> Ordering {
        self.signed_error
    }
    pub fn error_ppm_magnitude(&self) -> Result<Ratio, Error> {
        self.relative_error.checked_mul(Ratio::integer(1_000_000))
    }
    pub fn warnings(&self) -> Vec<&'static str> {
        let mut w = vec![
            "nominal_clock_only",
            "clock_tolerance_not_modelled",
            "cpu_schedulability_not_verified",
        ];
        if self.behavior.manual_reload() {
            w.push("software_reload_latency_not_compensated");
        }
        if self.repeats > 1 {
            w.push("software_accumulation_required");
        }
        if self.request.purpose == Purpose::SquareWave {
            w.push("gpio_toggle_latency_not_modelled");
        }
        if self.request.clock.divider != 12 {
            w.push("custom_clock_register_setup_not_certified");
        }
        w
    }
}
pub fn encode(behavior: Behavior, counts: u32) -> Result<Registers, Error> {
    if counts == 0 || counts > behavior.capacity() {
        return Err(Error::RegisterRange);
    }
    let r = behavior.capacity() - counts;
    Ok(match behavior {
        Behavior::Manual16 => Registers {
            th: (r >> 8) as u8,
            tl: (r & 255) as u8,
        },
        Behavior::Manual13 => Registers {
            th: (r >> 5) as u8,
            tl: (r & 31) as u8,
        },
        Behavior::Auto8 => Registers {
            th: r as u8,
            tl: r as u8,
        },
    })
}
/// Mode 0 upper TL bits are not counter bits; they are ignored on inspection, cleared on encoding.
pub fn decode(behavior: Behavior, r: Registers) -> (u32, u32) {
    match behavior {
        Behavior::Manual16 => {
            let n = 65536 - (u32::from(r.th) * 256 + u32::from(r.tl));
            (n, n)
        }
        Behavior::Manual13 => {
            let n = 8192 - (u32::from(r.th) * 32 + u32::from(r.tl & 31));
            (n, n)
        }
        Behavior::Auto8 => (256 - u32::from(r.tl), 256 - u32::from(r.th)),
    }
}
/// Distinguish passive hardware behavior from a plan which requires software reload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Inspection {
    pub first_seconds: Ratio,
    pub following_without_software_reload_seconds: Ratio,
    pub nominal_reloaded_seconds: Ratio,
}
pub fn inspect(clock: Clock, behavior: Behavior, r: Registers) -> Result<Inspection, Error> {
    let (first, nominal) = decode(behavior, r);
    let t = clock.tick_seconds()?;
    let free_running = if behavior.manual_reload() {
        behavior.capacity()
    } else {
        nominal
    };
    Ok(Inspection {
        first_seconds: t.checked_mul(Ratio::integer(first as u128))?,
        following_without_software_reload_seconds: t
            .checked_mul(Ratio::integer(free_running as u128))?,
        nominal_reloaded_seconds: t.checked_mul(Ratio::integer(nominal as u128))?,
    })
}

fn make_plan(
    request: Request,
    behavior: Behavior,
    counts: u32,
    repeats: u32,
) -> Result<ValidatedPlan, Error> {
    if request.target.value() == Ratio::ZERO || repeats == 0 {
        return Err(Error::TargetRange);
    }
    let registers = encode(behavior, counts)?;
    // A generated plan initializes both timer bytes from the same encoded count,
    // so its first and reloaded intervals are equal. `inspect` also computes the
    // unrelated free-running interval, which need not fit the public Ratio type.
    let tick_seconds = request
        .clock
        .tick_seconds()?
        .checked_mul(Ratio::integer(u128::from(counts)))?;
    let first_tick_seconds = tick_seconds;
    let edge_factor = if request.purpose == Purpose::SquareWave {
        2
    } else {
        1
    };
    let actual_period =
        tick_seconds.checked_mul(Ratio::integer(u128::from(repeats) * edge_factor))?;
    let actual = match request.target {
        Target::PeriodSeconds(_) => actual_period,
        Target::FrequencyHz(_) => Ratio::ONE.checked_div(actual_period)?,
    };
    let requested = request.target.value();
    let error_magnitude = actual.abs_diff(requested)?;
    Ok(ValidatedPlan {
        request,
        behavior,
        counts,
        repeats,
        registers,
        first_tick_seconds,
        tick_seconds,
        actual_period,
        signed_error: actual.cmp(&requested),
        error_magnitude,
        relative_error: error_magnitude.checked_div(requested)?,
    })
}
/// Explicit Advanced-style single-overflow calculation. Range is checked BEFORE rounding.
pub fn solve_single(
    request: Request,
    behavior: Behavior,
    rounding: Rounding,
) -> Result<ValidatedPlan, Error> {
    if request.target.value() == Ratio::ZERO {
        return Err(Error::TargetRange);
    }
    let factor = if request.purpose == Purpose::SquareWave {
        2
    } else {
        1
    };
    let desired = request
        .target
        .period()?
        .checked_div(Ratio::integer(factor))?
        .checked_div(request.clock.tick_seconds()?)?;
    let n = round_counts(desired, behavior.capacity(), rounding)?;
    make_plan(request, behavior, n, 1)
}

/// Shared count arithmetic does not imply shared register or reload semantics.
pub(crate) fn round_counts(
    desired: Ratio,
    capacity: u32,
    rounding: Rounding,
) -> Result<u32, Error> {
    if desired < Ratio::ONE || desired > Ratio::integer(capacity as u128) {
        return Err(Error::TargetRange);
    }
    let floor = desired.floor();
    let rem = desired.numerator() % desired.denominator();
    let up = match rounding {
        Rounding::Floor => false,
        Rounding::Ceil => rem != 0,
        Rounding::NearestTiesUp => rem >= desired.denominator() - rem,
    };
    u32::try_from(floor + u128::from(up)).map_err(|_| Error::Overflow)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Search {
    pub max_repeats: u32,
    pub include_mode0: bool,
}
impl Default for Search {
    fn default() -> Self {
        Self {
            max_repeats: 1,
            include_mode0: false,
        }
    }
}
#[derive(Clone, Debug)]
pub struct Recommendations {
    pub plans: Vec<ValidatedPlan>,
    /// Number of hardware candidates compared with exact, unbounded search arithmetic.
    pub evaluated_candidates: usize,
    /// Only optimal within the declared classic-mode, fixed-count/fixed-repeat search domain.
    pub searched_max_repeats: u32,
    /// False when a globally ranked alternative cannot fit the public Ratio result type.
    /// `plans[0]` is always the globally best candidate when this function succeeds.
    pub top_three_complete: bool,
    search: Search,
}
impl Recommendations {
    /// The exact search settings used to produce this result.
    pub const fn search(&self) -> Search {
        self.search
    }
}
struct RankedCandidate {
    behavior: Behavior,
    counts: u32,
    repeats: u32,
    total_counts: u64,
    distance: BigUint,
}

fn rank_candidate(a: &RankedCandidate, b: &RankedCandidate, frequency: bool) -> Ordering {
    // T = total_num / total_den is the ideal (possibly >u128) timer count.
    // Period relative error is |K-T|/T, so compare distances. Frequency
    // relative error is |K-T|/K, so compare distance/K by cross multiplication.
    let error_order = if frequency {
        (&a.distance * b.total_counts).cmp(&(&b.distance * a.total_counts))
    } else {
        a.distance.cmp(&b.distance)
    };
    error_order
        .then_with(|| (a.repeats > 1).cmp(&(b.repeats > 1)))
        .then_with(|| a.behavior.manual_reload().cmp(&b.behavior.manual_reload()))
        .then_with(|| a.repeats.cmp(&b.repeats))
        .then_with(|| a.behavior.cmp(&b.behavior))
        .then_with(|| a.counts.cmp(&b.counts))
}
/// Compare floor AND ceil under the requested objective; frequency error is not period error.
/// No mode-3, enhanced-MCU model, dynamic reload/dithering or latency compensation is assumed.
pub fn recommend(request: Request, search: Search) -> Result<Recommendations, Error> {
    if search.max_repeats == 0 || search.max_repeats > 4096 {
        return Err(Error::SearchBudget);
    }
    if request.target.value() == Ratio::ZERO {
        return Err(Error::TargetRange);
    }
    let factor = if request.purpose == Purpose::SquareWave {
        2u32
    } else {
        1
    };
    let period = request.target.period()?;
    let clock_hz = request.clock.hz();
    // Keep intermediate search arithmetic exact even when the ideal count
    // exceeds the u128 representation used for public result fractions.
    let total_num = BigUint::from(period.numerator()) * BigUint::from(clock_hz.numerator());
    let total_den = BigUint::from(period.denominator())
        * BigUint::from(clock_hz.denominator())
        * BigUint::from(request.clock.divider())
        * BigUint::from(factor);
    let max_counts = u64::from(65536u32) * u64::from(search.max_repeats);
    if total_num < total_den || total_num > &total_den * max_counts {
        return Err(Error::TargetRange);
    }
    let modes: &[Behavior] = if search.include_mode0 {
        &[Behavior::Manual16, Behavior::Auto8, Behavior::Manual13]
    } else {
        &[Behavior::Manual16, Behavior::Auto8]
    };
    let mut best: Vec<RankedCandidate> = Vec::new();
    let mut evaluated = 0usize;
    let frequency = matches!(request.target, Target::FrequencyHz(_));
    for &mode in modes {
        for repeat in 1..=search.max_repeats {
            let repeat_den = &total_den * repeat;
            // This pair has its continuous target outside hardware range: do not clamp it.
            if total_num < repeat_den || total_num > &repeat_den * mode.capacity() {
                continue;
            }
            let (quotient, remainder) = (&total_num / &repeat_den, &total_num % &repeat_den);
            // The capacity check above proves quotient <= 65536.
            let lo = quotient.to_u32_digits().first().copied().unwrap_or(0);
            let hi = lo + u32::from(remainder != BigUint::ZERO);
            for (i, n) in [lo, hi].into_iter().enumerate() {
                if i == 1 && lo == hi {
                    continue;
                }
                if n == 0 || n > mode.capacity() {
                    continue;
                }
                let total_counts = u64::from(n) * u64::from(repeat);
                let scaled = &total_den * total_counts;
                let distance = if scaled >= total_num {
                    scaled - &total_num
                } else {
                    &total_num - scaled
                };
                let candidate = RankedCandidate {
                    behavior: mode,
                    counts: n,
                    repeats: repeat,
                    total_counts,
                    distance,
                };
                let position = best
                    .iter()
                    .position(|other| {
                        rank_candidate(&candidate, other, frequency) == Ordering::Less
                    })
                    .unwrap_or(best.len());
                if position < 3 {
                    best.insert(position, candidate);
                    best.truncate(3);
                }
                evaluated += 1;
            }
        }
    }
    if best.is_empty() {
        return Err(Error::TargetRange);
    }
    let mut plans = Vec::with_capacity(best.len());
    let mut top_three_complete = true;
    for candidate in best {
        match make_plan(
            request.clone(),
            candidate.behavior,
            candidate.counts,
            candidate.repeats,
        ) {
            Ok(plan) => plans.push(plan),
            Err(Error::Overflow) if !plans.is_empty() => {
                top_three_complete = false;
                break;
            }
            Err(error) => return Err(error),
        }
    }
    Ok(Recommendations {
        plans,
        evaluated_candidates: evaluated,
        searched_max_repeats: search.max_repeats,
        top_three_complete,
        search,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request(target: Target) -> Request {
        Request {
            clock: Clock::new(Ratio::integer(12_000_000), 12).unwrap(),
            target,
            purpose: Purpose::Event,
            timer: Timer::T0,
        }
    }
    #[test]
    fn classic_1ms() {
        let p = solve_single(
            request(Target::PeriodSeconds(Ratio::new(1, 1000).unwrap())),
            Behavior::Manual16,
            Rounding::NearestTiesUp,
        )
        .unwrap();
        assert_eq!(p.registers(), Registers { th: 0xfc, tl: 0x18 });
        assert_eq!(p.error_magnitude(), Ratio::ZERO);
        assert!(p
            .warnings()
            .contains(&"software_reload_latency_not_compensated"));
    }
    #[test]
    fn every_register_encoding_roundtrips() {
        for b in [Behavior::Manual13, Behavior::Manual16, Behavior::Auto8] {
            for n in 1..=b.capacity() {
                assert_eq!(decode(b, encode(b, n).unwrap()), (n, n));
            }
        }
    }
    #[test]
    fn mode2_first_cycle_is_independent() {
        for th in 0..=255 {
            for tl in 0..=255 {
                assert_eq!(
                    decode(Behavior::Auto8, Registers { th, tl }),
                    (256 - u32::from(tl), 256 - u32::from(th))
                );
            }
        }
    }
    #[test]
    fn range_before_rounding() {
        let r = request(Target::PeriodSeconds(Ratio::new(1, 2_000_000).unwrap()));
        assert_eq!(
            solve_single(r, Behavior::Manual16, Rounding::Ceil),
            Err(Error::TargetRange)
        );
    }
    #[test]
    fn frequency_objective_differs_from_period() {
        let r = request(Target::FrequencyHz(Ratio::integer(410_000)));
        assert_eq!(
            recommend(r, Search::default()).unwrap().plans[0].counts(),
            3
        );
        let r = request(Target::PeriodSeconds(Ratio::new(1, 410_000).unwrap()));
        assert_eq!(
            recommend(r, Search::default()).unwrap().plans[0].counts(),
            2
        );
    }
    #[test]
    fn precise_targets_keep_the_globally_best_count() {
        let almost_one = Ratio::parse_decimal(&format!("1.{}1", "0".repeat(36))).unwrap();
        let search = Search {
            max_repeats: 16,
            include_mode0: false,
        };
        for target in [
            Target::FrequencyHz(almost_one),
            Target::PeriodSeconds(almost_one),
        ] {
            let result = recommend(request(target), search).unwrap();
            let best = &result.plans[0];
            assert_eq!(best.behavior(), Behavior::Manual16);
            assert_eq!((best.counts(), best.repeats()), (62500, 16));
            assert_eq!(best.actual_period_seconds(), Ratio::ONE);
            assert_eq!(
                best.error_magnitude(),
                Ratio::new(1, 10u128.pow(37)).unwrap()
            );
            if matches!(target, Target::FrequencyHz(_)) {
                assert!(!result.top_three_complete);
            }
        }
    }
    #[test]
    fn unrepresentable_global_best_is_not_replaced_by_a_worse_plan() {
        let target = Ratio::parse_decimal(&format!("1.000017{}1", "0".repeat(30))).unwrap();
        assert_eq!(
            recommend(
                request(Target::FrequencyHz(target)),
                Search {
                    max_repeats: 16,
                    include_mode0: false,
                }
            )
            .unwrap_err(),
            Error::Overflow
        );
    }
    #[test]
    fn plan_does_not_require_unrelated_free_running_interval_to_fit() {
        let clock_numerator = u128::MAX - 2;
        let clock_denominator = clock_numerator / 120_000;
        let clock =
            Clock::new(Ratio::new(clock_numerator, clock_denominator).unwrap(), 12).unwrap();
        let target = Ratio::new(clock_denominator * 12 * 4096, clock_numerator).unwrap();
        let request = Request {
            clock,
            target: Target::PeriodSeconds(target),
            purpose: Purpose::Event,
            timer: Timer::T0,
        };

        // Inspecting a possible free-running 65536-count interval still overflows.
        let registers = encode(Behavior::Manual16, 4096).unwrap();
        assert_eq!(
            inspect(clock, Behavior::Manual16, registers),
            Err(Error::Overflow)
        );

        let recommended = recommend(request.clone(), Search::default()).unwrap();
        let best = &recommended.plans[0];
        assert_eq!(
            (best.behavior(), best.counts(), best.repeats()),
            (Behavior::Manual16, 4096, 1)
        );
        assert_eq!(best.first_tick_seconds(), target);
        assert_eq!(best.nominal_reload_interval_seconds(), target);
        assert_eq!(best.actual_period_seconds(), target);
        assert_eq!(best.error_magnitude(), Ratio::ZERO);

        let single = solve_single(request, Behavior::Manual16, Rounding::NearestTiesUp).unwrap();
        assert_eq!(single.actual_period_seconds(), target);
        assert_eq!(single.error_magnitude(), Ratio::ZERO);
    }
    #[test]
    fn square_wave_halves_edge_period() {
        let mut r = request(Target::FrequencyHz(Ratio::integer(1000)));
        r.purpose = Purpose::SquareWave;
        let p = solve_single(r, Behavior::Manual16, Rounding::NearestTiesUp).unwrap();
        assert_eq!(p.counts(), 500);
        assert_eq!(p.actual_frequency_hz().unwrap(), Ratio::integer(1000));
    }
    #[test]
    fn accumulation_is_explicit_and_bounded() {
        let r = request(Target::PeriodSeconds(Ratio::ONE));
        assert!(recommend(r.clone(), Search::default()).is_err());
        let p = recommend(
            r,
            Search {
                max_repeats: 100,
                include_mode0: false,
            },
        )
        .unwrap()
        .plans
        .remove(0);
        assert_eq!(p.actual_period_seconds(), Ratio::ONE);
        assert!(p.repeats() > 1);
    }
    #[test]
    fn plan_is_bound_to_clock() {
        let r = request(Target::PeriodSeconds(Ratio::new(1, 1000).unwrap()));
        let p = solve_single(r.clone(), Behavior::Manual16, Rounding::Floor).unwrap();
        assert_eq!(p.request(), &r);
    }
    #[test]
    fn reject_bad_budget() {
        assert!(recommend(
            request(Target::PeriodSeconds(Ratio::ONE)),
            Search {
                max_repeats: 4097,
                include_mode0: false
            }
        )
        .is_err());
    }
    #[test]
    fn zero_targets_have_consistent_public_errors() {
        for target in [
            Target::PeriodSeconds(Ratio::ZERO),
            Target::FrequencyHz(Ratio::ZERO),
        ] {
            let r = request(target);
            assert_eq!(
                solve_single(r.clone(), Behavior::Manual16, Rounding::NearestTiesUp),
                Err(Error::TargetRange)
            );
            assert_eq!(
                recommend(r, Search::default()).unwrap_err(),
                Error::TargetRange
            );
        }
    }
}
