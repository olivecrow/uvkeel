//! Stable error categories shared by all operations.
pub type Result<T> = std::result::Result<T, UvError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UvError {
    InvalidInput,
    Cancelled,
    NoValidLayout,
    DegenerateGeometry,
    WorkerSetupFailed,
    StripRejected,
    InvalidActiveEdge,
    TrimOutOfBounds,
}

impl std::fmt::Display for UvError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidInput => "invalid input or options",
            Self::Cancelled => "operation cancelled",
            Self::NoValidLayout => "no verified layout within the search budget",
            Self::DegenerateGeometry => "degenerate triangle",
            Self::StripRejected => "selection cannot be fully recovered as quad strips",
            Self::InvalidActiveEdge => "active edge is not a recovered quad side",
            Self::TrimOutOfBounds => "invalid trim band or offset outside its clamped axes",
            Self::WorkerSetupFailed => "could not start workers",
        })
    }
}
impl std::error::Error for UvError {}

/// Numeric return codes of the C interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum UvStatus {
    Ok = 0,
    InvalidInput = 1,
    Cancelled = 2,
    NoValidLayout = 3,
    DegenerateGeometry = 4,
    WorkerSetupFailed = 5,
    StripRejected = 6,
    InvalidActiveEdge = 7,
    TrimOutOfBounds = 8,
    Panic = 99,
}
impl From<UvError> for UvStatus {
    fn from(error: UvError) -> Self {
        match error {
            UvError::InvalidInput => Self::InvalidInput,
            UvError::Cancelled => Self::Cancelled,
            UvError::NoValidLayout => Self::NoValidLayout,
            UvError::DegenerateGeometry => Self::DegenerateGeometry,
            UvError::StripRejected => Self::StripRejected,
            UvError::InvalidActiveEdge => Self::InvalidActiveEdge,
            UvError::TrimOutOfBounds => Self::TrimOutOfBounds,
            UvError::WorkerSetupFailed => Self::WorkerSetupFailed,
        }
    }
}
