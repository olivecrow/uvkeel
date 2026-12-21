//! Geometry and results shared between algorithms.
use glam::{DVec2, DVec3};

/// One corner of an oriented input triangle. Equal positions can be welded
/// only if both opaque tags agree. Use zero for tags you wish to ignore.
#[derive(Debug, Clone, Copy, Default)]
pub struct TriangleCorner {
    pub position: DVec3,
    pub index: i32,
    pub slot: i32,
    /// Source coordinates used by Seams mode.
    pub uv: DVec2,
}

/// Triangle list with a positive relative linear scale.
#[derive(Debug, Clone)]
pub struct UvChart {
    pub points: Vec<DVec2>,
    pub weight: f64,
}

/// Rotation and scale as a complex number, plus the pixel position of
/// the first input corner. The local origin keeps large offsets accurate.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Placement {
    pub scaled_rot: DVec2,
    pub offset: DVec2,
}
impl Placement {
    /// Transform an input point using the chart's first corner as origin.
    pub fn transform_point(&self, point: DVec2, origin: DVec2) -> DVec2 {
        self.scaled_rot.rotate(point - origin) + self.offset
    }
    /// Return normalized coordinates for a pixel-sized destination.
    pub fn to_uv(&self, point: DVec2, origin: DVec2, dimensions: DVec2) -> DVec2 {
        self.transform_point(point, origin) / dimensions
    }
}

/// Automatic charting, source seam preservation or coplanar projection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(i32)]
pub enum UnwrapMode {
    #[default]
    Auto = 0,
    Seams = 1,
    Planar = 2,
    /// Respect explicit cuts and tags without a dihedral threshold or source UVs.
    Manual = 3,
}
/// Hull alignment plus turns, turns only, or original orientation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(i32)]
pub enum RotationMode {
    #[default]
    Auto = 0,
    Quarter = 1,
    Fixed = 2,
}
/// Strategy that produced the returned placements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(i32)]
pub enum PackMethod {
    #[default]
    Shelf = 0,
    Contours = 1,
    MaxRects = 2,
    SingleChart = 3,
    SquareGrid = 4,
    Boxes = 5,
}
/// Termination condition of a successful search.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(i32)]
pub enum StopReason {
    #[default]
    AttemptLimit = 0,
    Target = 1,
    Bound = 2,
    TimeLimit = 3,
    Stalled = 4,
}
/// Active constraint on the scale in the selected orientation model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(i32)]
pub enum UpperBoundReason {
    #[default]
    ImageArea = 0,
    ChartExtent = 1,
    SquareGrid = 2,
    RectangleArea = 3,
    DensityLimit = 4,
}

/// Witness pair in original triangle order. False indicates a short gutter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConflictPair {
    pub triangle_a: usize,
    pub triangle_b: usize,
    pub is_overlap: bool,
}

/// Counts are per pair for overlaps and padding, per face for other errors.
/// Total area is unsigned and excludes collapsed faces.
#[derive(Debug, Default, Clone)]
pub struct ValidationSummary {
    pub overlaps: usize,
    pub padding_violations: usize,
    pub collapsed: usize,
    pub outside: usize,
    pub exact_tests: usize,
    pub broad_tests: usize,
    pub incomplete: bool,
    pub total_area: f64,
    pub examples: Vec<ConflictPair>,
}
impl ValidationSummary {
    /// A truncated audit cannot establish validity.
    pub fn is_valid(&self) -> bool {
        !self.incomplete
            && self.overlaps == 0
            && self.padding_violations == 0
            && self.collapsed == 0
            && self.outside == 0
    }
}
