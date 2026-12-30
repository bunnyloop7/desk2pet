pub mod palette;
pub mod pose;
pub mod raster;
pub mod scene;

pub use palette::{BodyShape, CatAppearance, Color, EarShape, Palette, StrideShape, TailShape};
pub use pose::build_frame;
pub use raster::{
    raster_side_px, rasterize_frame, CachePlan, FrameBudgetTracker, RenderStrategy, RgbaBuffer,
    CACHE_CAP_BYTES, MAX_LIVE_RASTER_PX,
};
pub use scene::{PartKind, PartTransform, PetVisualFrame, ShapePrimitive, Style};
