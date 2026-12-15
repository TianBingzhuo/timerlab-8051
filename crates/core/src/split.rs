//! Classic Timer0 Mode3: TL0/TH0 are independent, manually reloaded 8-bit lanes.
//! This restricted contract reserves Timer0 and Timer1, including UART baud use.
//! It is separate from the Mode2 auto-reload and ordinary Timer1 calculation models.
use crate::timer::round_counts;
use crate::{Clock, Error, Inspection, Ratio, Rounding, Target};
use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceState {
    Unknown,
    Available,
    InUse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resource {
    Timer0,
    Timer1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resources {
    pub timer0: ResourceState,
    pub timer1: ResourceState,
}

impl Default for Resources {
    fn default() -> Self {
        Self {
            timer0: ResourceState::Unknown,
            timer1: ResourceState::Unknown,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitError {
    Calculation(Error),
    ResourceUnknown(Resource),
    ResourceInUse(Resource),
}

impl From<Error> for SplitError {
    fn from(value: Error) -> Self {
        Self::Calculation(value)
    }
}

impl std::fmt::Display for SplitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for SplitError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lane {
    Low,
    High,
}

impl Lane {
    pub const fn register(self) -> &'static str {
        match self {
            Self::Low => "TL0",
            Self::High => "TH0",
        }
    }
    pub const fn run_bit(self) -> &'static str {
        match self {
            Self::Low => "TR0",
            Self::High => "TR1",
        }
    }
    pub const fn overflow_bit(self) -> &'static str {
        match self {
            Self::Low => "TF0",
            Self::High => "TF1",
        }
    }
    pub const fn enable_bit(self) -> &'static str {
        match self {
            Self::Low => "ET0",
            Self::High => "ET1",
        }
    }
    pub const fn c51_interrupt(self) -> u8 {
        match self {
            Self::Low => 1,
            Self::High => 3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplitRequest {
    pub clock: Clock,
    pub low: Target,
    pub high: Target,
    pub rounding: Rounding,
}

/// Immutable results bind each target to its one register, resource and reload model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanePlan {
    lane: Lane,
    target: Target,
    counts: u32,
    reload: u8,
    intervals: Inspection,
    error_sign: Ordering,
    error_magnitude: Ratio,
    relative_error: Ratio,
}

impl LanePlan {
    pub const fn lane(&self) -> Lane {
        self.lane
    }
    pub const fn target(&self) -> Target {
        self.target
    }
    pub const fn counts(&self) -> u32 {
        self.counts
    }
    pub const fn reload(&self) -> u8 {
        self.reload
    }
    pub const fn intervals(&self) -> Inspection {
        self.intervals
    }
    pub const fn error_sign(&self) -> Ordering {
        self.error_sign
    }
    pub const fn error_magnitude(&self) -> Ratio {
        self.error_magnitude
    }
    pub fn error_ppm_magnitude(&self) -> Result<Ratio, Error> {
        self.relative_error.checked_mul(Ratio::integer(1_000_000))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SplitPlan {
    request: SplitRequest,
    low: LanePlan,
    high: LanePlan,
}

impl SplitPlan {
    pub const fn request(&self) -> SplitRequest {
        self.request
    }
    pub fn low(&self) -> &LanePlan {
        &self.low
    }
    pub fn high(&self) -> &LanePlan {
        &self.high
    }
}

/// Read-only register inspection needs no resource reservation. /12 is explicit.
pub fn inspect_split(clock: Clock, low: u8, high: u8) -> Result<[Inspection; 2], Error> {
    if clock.divider() != 12 {
        return Err(Error::Unsupported);
    }
    let tick = clock.tick_seconds()?;
    let inspect = |register: u8| -> Result<Inspection, Error> {
        let first = tick.checked_mul(Ratio::integer(256 - u128::from(register)))?;
        Ok(Inspection {
            first_seconds: first,
            following_without_software_reload_seconds: tick.checked_mul(Ratio::integer(256))?,
            nominal_reloaded_seconds: first,
        })
    };
    Ok([inspect(low)?, inspect(high)?])
}

fn lane_plan(
    clock: Clock,
    lane: Lane,
    target: Target,
    rounding: Rounding,
) -> Result<LanePlan, Error> {
    if target.value() == Ratio::ZERO {
        return Err(Error::TargetRange);
    }
    let tick = clock.tick_seconds()?;
    let counts = round_counts(target.period()?.checked_div(tick)?, 256, rounding)?;
    let reload = (256 - counts) as u8;
    let intervals = inspect_split(clock, reload, reload)?[0];
    let actual = match target {
        Target::PeriodSeconds(_) => intervals.nominal_reloaded_seconds,
        Target::FrequencyHz(_) => Ratio::ONE.checked_div(intervals.nominal_reloaded_seconds)?,
    };
    let magnitude = actual.abs_diff(target.value())?;
    Ok(LanePlan {
        lane,
        target,
        counts,
        reload,
        intervals,
        error_sign: actual.cmp(&target.value()),
        error_magnitude: magnitude,
        relative_error: magnitude.checked_div(target.value())?,
    })
}

/// Single overflow per lane, no accumulation, auto-reload, phase alignment or waveform promise.
/// The reservation is a caller declaration, not hardware discovery. The first backend
/// halts ordinary Timer1 (its Mode3); documented concurrent baud uses are outside this contract.
pub fn solve_split(request: SplitRequest, resources: Resources) -> Result<SplitPlan, SplitError> {
    for (resource, state) in [
        (Resource::Timer0, resources.timer0),
        (Resource::Timer1, resources.timer1),
    ] {
        match state {
            ResourceState::Unknown => return Err(SplitError::ResourceUnknown(resource)),
            ResourceState::InUse => return Err(SplitError::ResourceInUse(resource)),
            ResourceState::Available => {}
        }
    }
    if request.clock.divider() != 12 {
        return Err(Error::Unsupported.into());
    }
    Ok(SplitPlan {
        request,
        low: lane_plan(request.clock, Lane::Low, request.low, request.rounding)?,
        high: lane_plan(request.clock, Lane::High, request.high, request.rounding)?,
    })
}
