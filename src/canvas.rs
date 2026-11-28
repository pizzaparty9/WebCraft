//! Canvas primitives: lyon-tessellated shapes converted into egui meshes,
//! plus the pan/zoom state for the canvas viewport.

use eframe::egui;
use lyon_tessellation::{
    geometry_builder::VertexBuffers, StrokeOptions, StrokeTessellator, StrokeVertex,
};
use lyon_tessellation::math::Point as LyonPoint;

pub fn lyon_to_egui_mesh(
    buffers: &VertexBuffers<egui::epaint::Vertex, u32>,
) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    mesh.vertices = buffers.vertices.clone();
    mesh.indices = buffers.indices.clone();
    mesh
}

pub fn tessellate_rect_outline(
    rect: egui::Rect,
    line_width: f32,
    color: egui::Color32,
) -> egui::Mesh {
    let mut geometry: VertexBuffers<egui::epaint::Vertex, u32> = VertexBuffers::new();
    let mut tessellator = StrokeTessellator::new();

    let mut builder = lyon_path::Path::builder();
    builder.begin(LyonPoint::new(rect.min.x, rect.min.y));
    builder.line_to(LyonPoint::new(rect.max.x, rect.min.y));
    builder.line_to(LyonPoint::new(rect.max.x, rect.max.y));
    builder.line_to(LyonPoint::new(rect.min.x, rect.max.y));
    builder.close();
    let path = builder.build();

    let _ = tessellator.tessellate_path(
        &path,
        &StrokeOptions::tolerance(0.01).with_line_width(line_width),
        &mut lyon_tessellation::BuffersBuilder::new(
            &mut geometry,
            |vertex: StrokeVertex| {
                let position = vertex.position();
                egui::epaint::Vertex {
                    pos: egui::pos2(position.x, position.y),
                    uv: egui::pos2(0.0, 0.0),
                    color,
                }
            },
        ),
    );

    lyon_to_egui_mesh(&geometry)
}

pub struct CanvasViewport {
    pub pan: egui::Vec2,
    pub zoom: f32,
}

impl Default for CanvasViewport {
    fn default() -> Self {
        Self {
            pan: egui::Vec2::ZERO,
            zoom: 1.0,
        }
    }
}
