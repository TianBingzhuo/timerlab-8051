//! Nominal timer mathematics; not a hardware timing or schedulability guarantee.
#![forbid(unsafe_code)]
pub mod ratio;
pub mod split;
pub mod timer;
pub mod uart;
pub use ratio::Ratio;
pub use timer::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Syntax,
    ZeroDenominator,
    Overflow,
    ClockRange,
    InvalidDivider,
    TargetRange,
    RegisterRange,
    Unsupported,
    SearchBudget,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self)
    }
}
impl std::error::Error for Error {}
