pub mod audio;
mod looks;
pub mod palette;
pub mod pose;
pub mod raster;
pub mod scene;
pub mod toy;

pub use audio::{encode_wav, synthesize_pcm, synthesize_wav, SAMPLE_RATE};
pub use looks::PetLook;
pub use palette::{
    BodyShape, CatAppearance, Color, EarShape, Palette, PetAppearance, StrideShape, TailShape,
};
pub use pose::{build_frame, build_frame_with_look};
pub use raster::{
    raster_side_px, rasterize_frame, rasterize_frame_at, CachePlan, FrameBudgetTracker,
    RenderStrategy, RgbaBuffer, CACHE_CAP_BYTES, MAX_LIVE_RASTER_PX,
};
pub use scene::{PartKind, PartTransform, PetVisualFrame, ShapePrimitive, Style};
pub use toy::{build_toy_frame, rasterize_toy};
