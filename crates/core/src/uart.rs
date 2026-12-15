//! Classic /12 Timer1 Mode2 baud generation alongside Timer0's split Mode3.
//! TR1/TF1/vector 3 belong to TH0; Timer1 itself needs no interrupt and is
//! stopped/started by selecting its Mode3/Mode2. This is not a UART driver.
use crate::split::{solve_split, ResourceState, Resources, SplitError, SplitPlan, SplitRequest};
use crate::timer::round_counts;
use crate::{Clock, Error, Ratio, Rounding};
use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SerialMode {
    Mode1EightBit,
    Mode3NineBit,
}
impl SerialMode {
    pub const fn number(self) -> u8 {
        match self {
            Self::Mode1EightBit => 1,
            Self::Mode3NineBit => 3,
        }
    }
    pub const fn data_bits(self) -> u8 {
        match self {
            Self::Mode1EightBit => 8,
            Self::Mode3NineBit => 9,
        }
    }
    /// SM2/TB8/RI/TI clear. Receiver selection is explicit; no ES enable.
    pub const fn scon(self, receiver_enabled: bool) -> u8 {
        let mode = match self {
            Self::Mode1EightBit => 0x40,
            Self::Mode3NineBit => 0xc0,
        };
        mode | if receiver_enabled { 0x10 } else { 0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UartSettings {
    pub target_baud: Ratio,
    pub smod: bool,
    pub mode: SerialMode,
    pub receiver_enabled: bool,
    /// Rounds the ideal Timer1 overflow counts, not a baud-rate recommendation.
    pub rounding: Rounding,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Timer1BaudPlan {
    clock: Clock,
    settings: UartSettings,
    counts: u32,
    reload: u8,
    actual_baud: Ratio,
    overflow_seconds: Ratio,
    error_sign: Ordering,
    relative_error: Ratio,
}
impl Timer1BaudPlan {
    pub const fn clock(&self) -> Clock {
        self.clock
    }
    pub const fn settings(&self) -> UartSettings {
        self.settings
    }
    pub const fn counts(&self) -> u32 {
        self.counts
    }
    pub const fn reload(&self) -> u8 {
        self.reload
    }
    pub const fn actual_baud(&self) -> Ratio {
        self.actual_baud
    }
    /// TL1 and TH1 get the same preload, so first and subsequent overflows agree.
    pub const fn overflow_seconds(&self) -> Ratio {
        self.overflow_seconds
    }
    pub const fn error_sign(&self) -> Ordering {
        self.error_sign
    }
    pub fn error_ppm_magnitude(&self) -> Result<Ratio, Error> {
        self.relative_error.checked_mul(Ratio::integer(1_000_000))
    }
}

/// Pure nominal calculation; it does not authorize writes to live resources.
/// baud = 2^SMOD * Fosc / (12 * 32 * counts), with ideal counts in 1..=256.
pub fn solve_timer1_baud(clock: Clock, settings: UartSettings) -> Result<Timer1BaudPlan, Error> {
    if clock.divider() != 12 {
        return Err(Error::Unsupported);
    }
    if settings.target_baud == Ratio::ZERO {
        return Err(Error::TargetRange);
    }
    let baud_divider = if settings.smod { 16 } else { 32 };
    let base = clock.hz().checked_div(Ratio::integer(12 * baud_divider))?;
    let counts = round_counts(
        base.checked_div(settings.target_baud)?,
        256,
        settings.rounding,
    )?;
    let actual_baud = base.checked_div(Ratio::integer(u128::from(counts)))?;
    Ok(Timer1BaudPlan {
        clock,
        settings,
        counts,
        reload: (256 - counts) as u8,
        actual_baud,
        overflow_seconds: clock
            .tick_seconds()?
            .checked_mul(Ratio::integer(u128::from(counts)))?,
        error_sign: actual_baud.cmp(&settings.target_baud),
        relative_error: actual_baud
            .abs_diff(settings.target_baud)?
            .checked_div(settings.target_baud)?,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplitUartRequest {
    pub split: SplitRequest,
    pub uart: UartSettings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplitUartResources {
    pub timers: Resources,
    /// Ownership of SCON, PCON.SMOD, UART state and RXD/TXD pin latches.
    /// Electrical routing and a particular MCU's capabilities remain external.
    pub uart: ResourceState,
}
impl Default for SplitUartResources {
    fn default() -> Self {
        Self {
            timers: Resources::default(),
            uart: ResourceState::Unknown,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UartError {
    Split(SplitError),
    Baud(Error),
    ResourceUnknown,
    ResourceInUse,
}
impl std::fmt::Display for UartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for UartError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SplitUartPlan {
    split: SplitPlan,
    uart: Timer1BaudPlan,
}
impl SplitUartPlan {
    pub fn split(&self) -> &SplitPlan {
        &self.split
    }
    pub fn uart(&self) -> &Timer1BaudPlan {
        &self.uart
    }
    pub fn request(&self) -> SplitUartRequest {
        SplitUartRequest {
            split: self.split.request(),
            uart: self.uart.settings(),
        }
    }
}

/// All three resources need explicit caller ownership. Timer1 is assigned to
/// this plan's baud generator, not silently borrowed from an existing UART.
pub fn solve_split_uart(
    request: SplitUartRequest,
    resources: SplitUartResources,
) -> Result<SplitUartPlan, UartError> {
    let split = solve_split(request.split, resources.timers).map_err(UartError::Split)?;
    match resources.uart {
        ResourceState::Unknown => return Err(UartError::ResourceUnknown),
        ResourceState::InUse => return Err(UartError::ResourceInUse),
        ResourceState::Available => {}
    }
    let uart = solve_timer1_baud(request.split.clock, request.uart).map_err(UartError::Baud)?;
    Ok(SplitUartPlan { split, uart })
}
