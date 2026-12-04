//! `ui-render`: Real `wgpu` GPU pipeline and safe-mode CPU fallback rasterizer,
//! sharing one Unicode text stack (rustybuzz + ab_glyph) and one SVG icon pipeline (resvg).

pub mod affine_image;
mod atlas_pack;
mod backdrop;
pub mod backend;
pub mod command;
pub mod cpu_backend;
pub mod cpu_font;
pub mod gpu_backend;
#[cfg(feature = "vector-mesh")]
pub mod mesh_gradient;
pub mod motion_path;
pub mod resources;
pub mod shapes;
pub mod soft_present;
pub mod text;
pub mod vector;
pub mod vector_asset;
#[cfg(feature = "vector-mesh")]
pub mod vector_mesh;
#[cfg(feature = "vector-mesh")]
pub use mesh_gradient::MeshGradient;
pub mod vector_paint;
pub mod vector_path;

pub use affine_image::AffineImage;
pub use backend::{BackendKind, RenderBackend, RenderStats};
pub use command::{CommandBuffer, DrawCommand};
pub use cpu_backend::CpuBackend;
pub use gpu_backend::{GpuBackend, SharedWindow};
pub use motion_path::{pose_transform, MotionPath, PathPose};
pub use resources::{
    AdaptiveProfile, GpuResourceBudget, GpuResourceStats, ImageResidency, RenderingProfile,
    ResourcePressure, ResourceSample,
};
pub use soft_present::SoftwarePresenter;
pub use text::{
    fit as fit_text, measure as measure_text, measure_face, measure_tracked, Face, Mask,
};
pub use vector_asset::{SvgError, VectorAsset, VectorFrame};
#[cfg(feature = "vector-mesh")]
pub use vector_mesh::VectorMesh;
pub use vector_paint::{GradientSpread, VectorPaint, VectorStop};
pub use vector_path::{
    FillRule, PathError, PathRasterSpec, VectorCap, VectorElement, VectorJoin, VectorPath,
    VectorPoint, VectorStroke, VectorTransform,
};

#[cfg(test)]
mod shader_validation {
    #[test]
    fn studio_shader_parses_and_validates() {
        let module = naga::front::wgsl::parse_str(include_str!("shader.wgsl"))
            .expect("studio shader must have valid WGSL syntax");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("studio shader must be valid for wgpu");
    }

    #[test]
    fn backdrop_blur_shader_parses_and_validates() {
        let module = naga::front::wgsl::parse_str(include_str!("blur.wgsl"))
            .expect("blur shader must have valid WGSL syntax");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("blur shader must be valid for wgpu");
    }
}
