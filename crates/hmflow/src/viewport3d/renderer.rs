//! Renderer wgpu multipaso: rejilla, escena CAD por cara, transparencia OIT
//! para la corona, fibras de construcción, aristas CAD y recorte curvo «Un paso».

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};

use bytemuck::{Pod, Zeroable};
use eframe::egui;
use eframe::egui_wgpu::{self, wgpu};
use wgpu::util::DeviceExt;

use super::grid::{self, Vertex};
use super::scene::{CadScene, CadViewMode, PASSAGE_BINS, PassageEnvelope, SceneVertex};
use super::visibility::{ClipPlane, MeridianItem, ShadingMode, VisibilityState};
use crate::mesh::{BladeEnd, ImpellerMesh, MeshVertex};

pub(crate) const SECTION_COLOR: egui::Color32 = egui::Color32::from_rgb(250, 212, 164);
pub(crate) const ROUNDING_COLOR: egui::Color32 = egui::Color32::from_rgb(255, 218, 83);

/// Máximo de grupos con bit de visibilidad directo en el uniforme (8 * 32 = 256).
const VISIBILITY_WORDS: usize = 8;

/// Desplazamiento de bits en `blade_bits` para las curvas de la rama *Meridiano*.
const MERIDIAN_BIT_BASE: u32 = 100;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Uniforms {
    view_proj: [[f32; 4]; 4],
    camera: [f32; 4],
    /// `[viewport_w, viewport_h, shroud_alpha, shroud_transparent_flag]`.
    viewport: [f32; 4],
    /// `[selected_face_group, hovered_face_group, selected_fiber, hovered_fiber]`.
    highlight: [u32; 4],
    visible_bits: [[u32; 4]; 2],
    /// Bits `0..100`: fibras visibles por `fiber_id`; bits `100..105`: curvas de *Meridiano*.
    blade_bits: [u32; 4],
    /// `[enabled (0/1), u_min, u_max, axis_angle]`.
    passage_meta: [f32; 4],
    /// Plano de corte `[nx, ny, nz, d]` (`dot(n, p) - d >= 0` visible; `n = 0` desactivado).
    clip_plane: [f32; 4],
    /// `[edge_width_scale, 0, 0, 0]`.
    visual_flags: [f32; 4],
    /// `[center_rad, half_width_rad, 0, 0]` por banda meridional `0..PASSAGE_BINS`.
    passage_bins: [[f32; 4]; PASSAGE_BINS],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GuideSegment {
    start: [f32; 3],
    end: [f32; 3],
    color: [f32; 4],
    width: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CadEdgeInstance {
    start: [f32; 3],
    end: [f32; 3],
    group_a: u32,
    group_b: u32,
    blade: u32,
    is_shroud: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FiberSegmentInstance {
    start: [f32; 3],
    end: [f32; 3],
    color: [f32; 4],
    fiber_id: u32,
    blade: u32,
}

struct OffscreenTargets {
    width: u32,
    height: u32,
    scene_color: wgpu::TextureView,
    scene_depth: wgpu::TextureView,
    oit_accum: wgpu::TextureView,
    oit_reveal: wgpu::TextureView,
    composite_bind_group: wgpu::BindGroup,
}

pub(crate) struct SceneResources {
    target_format: wgpu::TextureFormat,
    grid_pipeline: wgpu::RenderPipeline,
    grid_offscreen_pipeline: wgpu::RenderPipeline,
    grid_vertex_buffer: wgpu::Buffer,
    grid_vertex_count: u32,
    mesh_pipeline: wgpu::RenderPipeline,
    cad_opaque_pipeline: wgpu::RenderPipeline,
    cad_oit_pipeline: wgpu::RenderPipeline,
    cad_edge_pipeline: wgpu::RenderPipeline,
    cad_fiber_pipeline: wgpu::RenderPipeline,
    composite_pipeline: wgpu::RenderPipeline,
    composite_layout: wgpu::BindGroupLayout,
    composite_sampler: wgpu::Sampler,
    offscreen: Option<OffscreenTargets>,
    guide_pipeline: wgpu::RenderPipeline,
    guide_buffers: [Option<(wgpu::Buffer, u32)>; 2],
    uploaded_mesh: Option<Weak<ImpellerMesh>>,
    mesh_vertex_buffer: Option<wgpu::Buffer>,
    mesh_index_buffer: Option<wgpu::Buffer>,
    mesh_index_count: u32,
    uploaded_cad: Option<Weak<CadScene>>,
    cad_vertex_buffer: Option<wgpu::Buffer>,
    cad_index_buffer: Option<wgpu::Buffer>,
    cad_edge_buffer: Option<wgpu::Buffer>,
    cad_edge_count: u32,
    cad_iso_buffer: Option<wgpu::Buffer>,
    cad_iso_count: u32,
    cad_span_profile_buffer: Option<wgpu::Buffer>,
    cad_span_profile_count: u32,
    cad_wire_buffer: Option<wgpu::Buffer>,
    cad_wire_count: u32,
    cad_fiber_buffer: Option<wgpu::Buffer>,
    cad_fiber_count: u32,
    cad_meridian_buffer: Option<wgpu::Buffer>,
    cad_meridian_count: u32,
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

pub(crate) fn install(rs: &egui_wgpu::RenderState, depth_format: wgpu::TextureFormat) -> bool {
    if rs
        .renderer
        .read()
        .callback_resources
        .get::<SceneResources>()
        .is_some()
    {
        return true;
    }
    let resources = SceneResources::new(&rs.device, rs.target_format, depth_format);
    rs.renderer.write().callback_resources.insert(resources);
    true
}

const OFFSCREEN_DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

impl SceneResources {
    fn new(
        device: &wgpu::Device,
        target_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
    ) -> Self {
        let grid_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hmflow_grid_shader"),
            source: wgpu::ShaderSource::Wgsl(GRID_SHADER.into()),
        });
        let mesh_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hmflow_mesh_shader"),
            source: wgpu::ShaderSource::Wgsl(MESH_SHADER.into()),
        });
        let cad_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hmflow_cad_shader"),
            source: wgpu::ShaderSource::Wgsl(CAD_SHADER.into()),
        });
        let cad_edge_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hmflow_cad_edge_shader"),
            source: wgpu::ShaderSource::Wgsl(CAD_EDGE_SHADER.into()),
        });
        let cad_fiber_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hmflow_cad_fiber_shader"),
            source: wgpu::ShaderSource::Wgsl(CAD_FIBER_SHADER.into()),
        });
        let composite_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hmflow_oit_composite_shader"),
            source: wgpu::ShaderSource::Wgsl(COMPOSITE_SHADER.into()),
        });
        let guide_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hmflow_blade_guides_shader"),
            source: wgpu::ShaderSource::Wgsl(GUIDE_SHADER.into()),
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("hmflow_scene_bind_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("hmflow_scene_pipeline_layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let make_grid = |label, dformat| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &grid_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4],
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::LineList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    unclipped_depth: false,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    conservative: false,
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: dformat,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &grid_shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: target_format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let grid_pipeline = make_grid("hmflow_grid_pipeline", depth_format);
        let grid_offscreen_pipeline = make_grid("hmflow_grid_offscreen_pipeline", OFFSCREEN_DEPTH);

        let mesh_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hmflow_mesh_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &mesh_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<MeshVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x3,
                        1 => Float32x3,
                        2 => Float32x4
                    ],
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &mesh_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        });

        let cad_vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<SceneVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![
                0 => Float32x3,
                1 => Float32x3,
                2 => Float32x4,
                3 => Uint32,
                4 => Uint32
            ],
        };

        let cad_opaque_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hmflow_cad_opaque_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &cad_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(cad_vertex_layout.clone())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: OFFSCREEN_DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &cad_shader,
                entry_point: Some("fs_opaque"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        });

        let cad_oit_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hmflow_cad_oit_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &cad_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(cad_vertex_layout)],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: OFFSCREEN_DEPTH,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &cad_shader,
                entry_point: Some("fs_oit"),
                targets: &[
                    Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba16Float,
                        blend: Some(wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::One,
                                operation: wgpu::BlendOperation::Add,
                            },
                            alpha: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::One,
                                operation: wgpu::BlendOperation::Add,
                            },
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    }),
                    Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::R8Unorm,
                        blend: Some(wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::Zero,
                                dst_factor: wgpu::BlendFactor::OneMinusSrc,
                                operation: wgpu::BlendOperation::Add,
                            },
                            alpha: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::Zero,
                                dst_factor: wgpu::BlendFactor::OneMinusSrc,
                                operation: wgpu::BlendOperation::Add,
                            },
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    }),
                ],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        });

        let cad_edge_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hmflow_cad_edges"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &cad_edge_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<CadEdgeInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x3,
                        1 => Float32x3,
                        2 => Uint32,
                        3 => Uint32,
                        4 => Uint32,
                        5 => Uint32
                    ],
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: OFFSCREEN_DEPTH,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &cad_edge_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        });

        let cad_fiber_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hmflow_cad_fibers"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &cad_fiber_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<FiberSegmentInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x3,
                        1 => Float32x3,
                        2 => Float32x4,
                        3 => Uint32,
                        4 => Uint32
                    ],
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: OFFSCREEN_DEPTH,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &cad_fiber_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        });

        let composite_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("hmflow_oit_composite_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let composite_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("hmflow_oit_composite_pipeline_layout"),
                bind_group_layouts: &[Some(&composite_layout)],
                immediate_size: 0,
            });
        let composite_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hmflow_oit_composite_pipeline"),
            layout: Some(&composite_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &composite_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &composite_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        let composite_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("hmflow_oit_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let guide_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hmflow_blade_guides"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &guide_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<GuideSegment>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4, 3 => Float32],
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &guide_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        });

        let vertices = grid::vertices();
        let grid_vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("hmflow_grid_vertices"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("hmflow_scene_uniform"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hmflow_scene_bind"),
            layout: &bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        Self {
            target_format,
            grid_pipeline,
            grid_offscreen_pipeline,
            grid_vertex_buffer,
            grid_vertex_count: vertices.len() as u32,
            mesh_pipeline,
            cad_opaque_pipeline,
            cad_oit_pipeline,
            cad_edge_pipeline,
            cad_fiber_pipeline,
            composite_pipeline,
            composite_layout,
            composite_sampler,
            offscreen: None,
            guide_pipeline,
            guide_buffers: [None, None],
            uploaded_mesh: None,
            mesh_vertex_buffer: None,
            mesh_index_buffer: None,
            mesh_index_count: 0,
            uploaded_cad: None,
            cad_vertex_buffer: None,
            cad_index_buffer: None,
            cad_edge_buffer: None,
            cad_edge_count: 0,
            cad_iso_buffer: None,
            cad_iso_count: 0,
            cad_span_profile_buffer: None,
            cad_span_profile_count: 0,
            cad_wire_buffer: None,
            cad_wire_count: 0,
            cad_fiber_buffer: None,
            cad_fiber_count: 0,
            cad_meridian_buffer: None,
            cad_meridian_count: 0,
            uniform,
            bind_group,
        }
    }

    fn ensure_offscreen(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        let w = width.clamp(1, 4096);
        let h = height.clamp(1, 4096);
        if self
            .offscreen
            .as_ref()
            .is_some_and(|t| t.width == w && t.height == h)
        {
            return;
        }
        let size = wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let make_tex = |label, format, usage| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let color_usage =
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let scene_color = make_tex("hmflow_scene_color", self.target_format, color_usage);
        let scene_depth = make_tex(
            "hmflow_scene_depth",
            OFFSCREEN_DEPTH,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let oit_accum = make_tex(
            "hmflow_oit_accum",
            wgpu::TextureFormat::Rgba16Float,
            color_usage,
        );
        let oit_reveal = make_tex(
            "hmflow_oit_reveal",
            wgpu::TextureFormat::R8Unorm,
            color_usage,
        );
        let composite_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hmflow_oit_composite_bind"),
            layout: &self.composite_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&scene_color),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&oit_accum),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&oit_reveal),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.composite_sampler),
                },
            ],
        });
        self.offscreen = Some(OffscreenTargets {
            width: w,
            height: h,
            scene_color,
            scene_depth,
            oit_accum,
            oit_reveal,
            composite_bind_group,
        });
    }
}

pub(crate) struct SceneCallback {
    pub view_proj: [[f32; 4]; 4],
    pub camera: [f32; 3],
    pub mesh: Option<Arc<ImpellerMesh>>,
    pub cad_scene: Option<Arc<CadScene>>,
    pub cad_view_mode: CadViewMode,
    pub visibility: VisibilityState,
    pub clip_plane: ClipPlane,
    pub shading: ShadingMode,
    pub passage_envelope: PassageEnvelope,
    pub shroud_opacity: f32,
    pub show_fibers: bool,
    pub show_meridian: bool,
    pub show_isocurves: bool,
    pub show_span_profiles: bool,
    pub show_triangulation: bool,
    pub show_grid: bool,
    pub edge_width: f32,
    pub selected_group_id: u32,
    pub hovered_group_id: u32,
    pub selected_fiber_id: u32,
    pub hovered_fiber_id: u32,
    pub viewport: [f32; 2],
    pub viewport_px: [u32; 2],
    pub gpu_uploads: Option<Arc<AtomicU64>>,
    pub edge_guides: Option<BladeEnd>,
    pub blade_only: bool,
}

fn visibility_bits(
    scene: Option<&CadScene>,
    mode: CadViewMode,
    visibility: &VisibilityState,
) -> [[u32; 4]; 2] {
    let mut words = [0u32; VISIBILITY_WORDS];
    if let Some(scene) = scene {
        for batch in &scene.batches {
            if visibility.shows_face(batch.group, mode, scene.blade_count) {
                let gid = batch.group_id as usize;
                let word = gid / 32;
                let bit = gid % 32;
                if word < VISIBILITY_WORDS {
                    words[word] |= 1u32 << bit;
                }
            }
        }
    }
    [
        [words[0], words[1], words[2], words[3]],
        [words[4], words[5], words[6], words[7]],
    ]
}

fn curve_visibility_bits(
    scene: Option<&CadScene>,
    mode: CadViewMode,
    visibility: &VisibilityState,
    show_fibers: bool,
    show_meridian: bool,
) -> [u32; 4] {
    let mut words = [0u32; 4];
    let mut set_bit = |idx: usize| {
        let word = idx / 32;
        let bit = idx % 32;
        if word < 4 {
            words[word] |= 1u32 << bit;
        }
    };
    if let Some(scene) = scene {
        for fiber in &scene.fibers {
            if (fiber.fiber_id as usize) < MERIDIAN_BIT_BASE as usize
                && visibility.shows_fiber(
                    fiber.blade,
                    fiber.kind,
                    show_fibers,
                    mode,
                    scene.blade_count,
                )
            {
                set_bit(fiber.fiber_id as usize);
            }
        }
    }
    for (i, item) in MeridianItem::ALL.iter().enumerate() {
        if visibility.shows_meridian(*item, show_meridian) {
            set_bit(MERIDIAN_BIT_BASE as usize + i);
        }
    }
    words
}

impl egui_wgpu::CallbackTrait for SceneCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &egui_wgpu::ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(resources) = resources.get_mut::<SceneResources>() else {
            return Vec::new();
        };
        let shroud_alpha = self.shroud_opacity.clamp(0.05, 1.0);
        let shroud_transparent = shroud_alpha < 0.99;
        let visible_bits = visibility_bits(
            self.cad_scene.as_deref(),
            self.cad_view_mode,
            &self.visibility,
        );
        let blade_bits = curve_visibility_bits(
            self.cad_scene.as_deref(),
            self.cad_view_mode,
            &self.visibility,
            self.show_fibers,
            self.show_meridian,
        );
        let passage_meta = [
            if self.passage_envelope.enabled {
                1.0
            } else {
                0.0
            },
            self.passage_envelope.u_min,
            self.passage_envelope.u_max,
            self.passage_envelope.axis_angle,
        ];
        let clip_plane = self
            .cad_scene
            .as_ref()
            .map_or([0.0; 4], |s| self.clip_plane.plane_equation(s.bounds));
        queue.write_buffer(
            &resources.uniform,
            0,
            bytemuck::bytes_of(&Uniforms {
                view_proj: self.view_proj,
                camera: [self.camera[0], self.camera[1], self.camera[2], 1.0],
                viewport: [
                    self.viewport[0],
                    self.viewport[1],
                    shroud_alpha,
                    if shroud_transparent { 1.0 } else { 0.0 },
                ],
                highlight: [
                    self.selected_group_id,
                    self.hovered_group_id,
                    self.selected_fiber_id,
                    self.hovered_fiber_id,
                ],
                visible_bits,
                blade_bits,
                passage_meta,
                clip_plane,
                visual_flags: [self.edge_width.clamp(0.4, 3.0), 0.0, 0.0, 0.0],
                passage_bins: self.passage_envelope.to_gpu_array(),
            }),
        );

        let cad_weak = self.cad_scene.as_ref().map(Arc::downgrade);
        let same_cad = match (&resources.uploaded_cad, &cad_weak) {
            (Some(a), Some(b)) => Weak::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same_cad {
            resources.uploaded_cad = cad_weak;
            resources.cad_vertex_buffer = None;
            resources.cad_index_buffer = None;
            resources.cad_edge_buffer = None;
            resources.cad_edge_count = 0;
            resources.cad_iso_buffer = None;
            resources.cad_iso_count = 0;
            resources.cad_span_profile_buffer = None;
            resources.cad_span_profile_count = 0;
            resources.cad_wire_buffer = None;
            resources.cad_wire_count = 0;
            resources.cad_fiber_buffer = None;
            resources.cad_fiber_count = 0;
            resources.cad_meridian_buffer = None;
            resources.cad_meridian_count = 0;
            if let Some(scene) = &self.cad_scene
                && !scene.vertices.is_empty()
                && !scene.indices.is_empty()
            {
                if let Some(counter) = &self.gpu_uploads {
                    counter.fetch_add(1, Ordering::Relaxed);
                }
                resources.cad_vertex_buffer = Some(device.create_buffer_init(
                    &wgpu::util::BufferInitDescriptor {
                        label: Some("hmflow_cad_vertices"),
                        contents: bytemuck::cast_slice(&scene.vertices),
                        usage: wgpu::BufferUsages::VERTEX,
                    },
                ));
                resources.cad_index_buffer = Some(device.create_buffer_init(
                    &wgpu::util::BufferInitDescriptor {
                        label: Some("hmflow_cad_indices"),
                        contents: bytemuck::cast_slice(&scene.indices),
                        usage: wgpu::BufferUsages::INDEX,
                    },
                ));
                if !scene.edge_segments.is_empty() {
                    let instances: Vec<CadEdgeInstance> = scene
                        .edge_segments
                        .iter()
                        .map(|seg| CadEdgeInstance {
                            start: seg.start,
                            end: seg.end,
                            group_a: seg.group_a,
                            group_b: seg.group_b,
                            blade: seg.blade,
                            is_shroud: seg.is_shroud,
                        })
                        .collect();
                    resources.cad_edge_buffer = Some(device.create_buffer_init(
                        &wgpu::util::BufferInitDescriptor {
                            label: Some("hmflow_cad_edges"),
                            contents: bytemuck::cast_slice(&instances),
                            usage: wgpu::BufferUsages::VERTEX,
                        },
                    ));
                    resources.cad_edge_count = instances.len() as u32;
                }
                if !scene.isocurves.is_empty() {
                    let instances: Vec<CadEdgeInstance> = scene
                        .isocurves
                        .iter()
                        .map(|seg| CadEdgeInstance {
                            start: seg.start,
                            end: seg.end,
                            group_a: seg.group_a,
                            group_b: seg.group_b,
                            blade: seg.blade,
                            // Bit 1 indica isocurva paramétrica de superficie.
                            is_shroud: seg.is_shroud | 2u32,
                        })
                        .collect();
                    resources.cad_iso_buffer = Some(device.create_buffer_init(
                        &wgpu::util::BufferInitDescriptor {
                            label: Some("hmflow_cad_isocurves"),
                            contents: bytemuck::cast_slice(&instances),
                            usage: wgpu::BufferUsages::VERTEX,
                        },
                    ));
                    resources.cad_iso_count = instances.len() as u32;
                }
                if !scene.span_profiles.is_empty() {
                    let instances: Vec<CadEdgeInstance> = scene
                        .span_profiles
                        .iter()
                        .map(|seg| CadEdgeInstance {
                            start: seg.start,
                            end: seg.end,
                            group_a: seg.group_a,
                            group_b: seg.group_b,
                            blade: seg.blade,
                            is_shroud: seg.is_shroud | 2u32,
                        })
                        .collect();
                    resources.cad_span_profile_buffer = Some(device.create_buffer_init(
                        &wgpu::util::BufferInitDescriptor {
                            label: Some("hmflow_cad_span_profiles"),
                            contents: bytemuck::cast_slice(&instances),
                            usage: wgpu::BufferUsages::VERTEX,
                        },
                    ));
                    resources.cad_span_profile_count = instances.len() as u32;
                }
                // Aristas de triangulación para modo Alámbrico y diagnóstico de malla.
                {
                    let mut wire = Vec::with_capacity(scene.triangle_count * 3);
                    for batch in &scene.batches {
                        let start = batch.index_start as usize;
                        let end = start + batch.index_count as usize;
                        let blade = batch.group.blade_index().unwrap_or(0);
                        let flags = u32::from(batch.group.is_shroud()) | 4u32;
                        for tri in scene.indices[start..end].as_chunks::<3>().0 {
                            let p0 = scene.vertices[tri[0] as usize].position;
                            let p1 = scene.vertices[tri[1] as usize].position;
                            let p2 = scene.vertices[tri[2] as usize].position;
                            for (a, b) in [(p0, p1), (p1, p2), (p2, p0)] {
                                wire.push(CadEdgeInstance {
                                    start: a,
                                    end: b,
                                    group_a: batch.group_id,
                                    group_b: batch.group_id,
                                    blade,
                                    is_shroud: flags,
                                });
                            }
                        }
                    }
                    if !wire.is_empty() {
                        resources.cad_wire_buffer = Some(device.create_buffer_init(
                            &wgpu::util::BufferInitDescriptor {
                                label: Some("hmflow_cad_triangulation"),
                                contents: bytemuck::cast_slice(&wire),
                                usage: wgpu::BufferUsages::VERTEX,
                            },
                        ));
                        resources.cad_wire_count = wire.len() as u32;
                    }
                }
                if !scene.fibers.is_empty() {
                    let mut fiber_segs = Vec::new();
                    for fiber in &scene.fibers {
                        let color = fiber.kind.color();
                        for pair in fiber.points.windows(2) {
                            fiber_segs.push(FiberSegmentInstance {
                                start: pair[0],
                                end: pair[1],
                                color,
                                fiber_id: fiber.fiber_id,
                                blade: fiber.fiber_id,
                            });
                        }
                    }
                    if !fiber_segs.is_empty() {
                        resources.cad_fiber_buffer = Some(device.create_buffer_init(
                            &wgpu::util::BufferInitDescriptor {
                                label: Some("hmflow_cad_fibers"),
                                contents: bytemuck::cast_slice(&fiber_segs),
                                usage: wgpu::BufferUsages::VERTEX,
                            },
                        ));
                        resources.cad_fiber_count = fiber_segs.len() as u32;
                    }
                }
                if !scene.meridian_curves.is_empty() {
                    let mut mer_segs = Vec::new();
                    for curve in &scene.meridian_curves {
                        let item_idx = MeridianItem::ALL
                            .iter()
                            .position(|&m| m == curve.item)
                            .unwrap_or(0) as u32;
                        let bit_idx = MERIDIAN_BIT_BASE + item_idx;
                        let color = curve.item.color();
                        for pair in curve.points.windows(2) {
                            mer_segs.push(FiberSegmentInstance {
                                start: pair[0],
                                end: pair[1],
                                color,
                                fiber_id: u32::MAX,
                                blade: bit_idx,
                            });
                        }
                    }
                    if !mer_segs.is_empty() {
                        resources.cad_meridian_buffer = Some(device.create_buffer_init(
                            &wgpu::util::BufferInitDescriptor {
                                label: Some("hmflow_cad_meridian"),
                                contents: bytemuck::cast_slice(&mer_segs),
                                usage: wgpu::BufferUsages::VERTEX,
                            },
                        ));
                        resources.cad_meridian_count = mer_segs.len() as u32;
                    }
                }
            }
        }

        // Si dibujamos una escena CAD, ejecutamos los pases offscreen (opaco + fibras + OIT)
        // en `prepare` y luego componemos un único triángulo en `paint`.
        if let Some(scene) = &self.cad_scene
            && self.viewport_px[0] > 0
            && self.viewport_px[1] > 0
        {
            resources.ensure_offscreen(device, self.viewport_px[0], self.viewport_px[1]);
            let draw_solid_fill = self.shading != ShadingMode::Wireframe;
            let draw_cad_edges = self.shading != ShadingMode::Shaded;
            let draw_wire = self.show_triangulation || self.shading == ShadingMode::Wireframe;
            if let Some(offscreen) = &resources.offscreen {
                // Pase 1: rejilla + caras opacas + aristas + isocurvas + triangulación + fibras + meridiano.
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("hmflow_cad_opaque_pass"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &offscreen.scene_color,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                            view: &offscreen.scene_depth,
                            depth_ops: Some(wgpu::Operations {
                                load: wgpu::LoadOp::Clear(1.0),
                                store: wgpu::StoreOp::Store,
                            }),
                            stencil_ops: None,
                        }),
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    pass.set_bind_group(0, &resources.bind_group, &[]);
                    if self.show_grid {
                        pass.set_pipeline(&resources.grid_offscreen_pipeline);
                        pass.set_vertex_buffer(0, resources.grid_vertex_buffer.slice(..));
                        pass.draw(0..resources.grid_vertex_count, 0..1);
                    }

                    if draw_solid_fill
                        && let (Some(vertices), Some(indices)) =
                            (&resources.cad_vertex_buffer, &resources.cad_index_buffer)
                    {
                        pass.set_pipeline(&resources.cad_opaque_pipeline);
                        pass.set_vertex_buffer(0, vertices.slice(..));
                        pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
                        for batch in &scene.batches {
                            if !self.visibility.shows_face(
                                batch.group,
                                self.cad_view_mode,
                                scene.blade_count,
                            ) || batch.index_count == 0
                            {
                                continue;
                            }
                            if shroud_transparent && batch.group.is_shroud() {
                                continue;
                            }
                            let end = batch.index_start + batch.index_count;
                            pass.draw_indexed(batch.index_start..end, 0, 0..1);
                        }
                    }

                    if draw_wire
                        && resources.cad_wire_count > 0
                        && let Some(wire_buffer) = &resources.cad_wire_buffer
                    {
                        pass.set_pipeline(&resources.cad_edge_pipeline);
                        pass.set_vertex_buffer(0, wire_buffer.slice(..));
                        pass.draw(0..6, 0..resources.cad_wire_count);
                    }

                    if self.show_isocurves
                        && resources.cad_iso_count > 0
                        && let Some(iso_buffer) = &resources.cad_iso_buffer
                    {
                        pass.set_pipeline(&resources.cad_edge_pipeline);
                        pass.set_vertex_buffer(0, iso_buffer.slice(..));
                        pass.draw(0..6, 0..resources.cad_iso_count);
                    }

                    if self.show_span_profiles
                        && resources.cad_span_profile_count > 0
                        && let Some(profile_buffer) = &resources.cad_span_profile_buffer
                    {
                        pass.set_pipeline(&resources.cad_edge_pipeline);
                        pass.set_vertex_buffer(0, profile_buffer.slice(..));
                        pass.draw(0..6, 0..resources.cad_span_profile_count);
                    }

                    if draw_cad_edges
                        && resources.cad_edge_count > 0
                        && let Some(edge_buffer) = &resources.cad_edge_buffer
                    {
                        pass.set_pipeline(&resources.cad_edge_pipeline);
                        pass.set_vertex_buffer(0, edge_buffer.slice(..));
                        pass.draw(0..6, 0..resources.cad_edge_count);
                    }

                    if self.show_fibers
                        && resources.cad_fiber_count > 0
                        && let Some(fiber_buffer) = &resources.cad_fiber_buffer
                    {
                        pass.set_pipeline(&resources.cad_fiber_pipeline);
                        pass.set_vertex_buffer(0, fiber_buffer.slice(..));
                        pass.draw(0..6, 0..resources.cad_fiber_count);
                    }

                    if self.show_meridian
                        && resources.cad_meridian_count > 0
                        && let Some(mer_buffer) = &resources.cad_meridian_buffer
                    {
                        pass.set_pipeline(&resources.cad_fiber_pipeline);
                        pass.set_vertex_buffer(0, mer_buffer.slice(..));
                        pass.draw(0..6, 0..resources.cad_meridian_count);
                    }
                }

                // Pase 2: transparencia independiente del orden (WBOIT) para la corona.
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("hmflow_cad_oit_pass"),
                        color_attachments: &[
                            Some(wgpu::RenderPassColorAttachment {
                                view: &offscreen.oit_accum,
                                depth_slice: None,
                                resolve_target: None,
                                ops: wgpu::Operations {
                                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                    store: wgpu::StoreOp::Store,
                                },
                            }),
                            Some(wgpu::RenderPassColorAttachment {
                                view: &offscreen.oit_reveal,
                                depth_slice: None,
                                resolve_target: None,
                                ops: wgpu::Operations {
                                    load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                                    store: wgpu::StoreOp::Store,
                                },
                            }),
                        ],
                        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                            view: &offscreen.scene_depth,
                            depth_ops: Some(wgpu::Operations {
                                load: wgpu::LoadOp::Load,
                                store: wgpu::StoreOp::Store,
                            }),
                            stencil_ops: None,
                        }),
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    if draw_solid_fill
                        && shroud_transparent
                        && let (Some(vertices), Some(indices)) =
                            (&resources.cad_vertex_buffer, &resources.cad_index_buffer)
                    {
                        pass.set_bind_group(0, &resources.bind_group, &[]);
                        pass.set_pipeline(&resources.cad_oit_pipeline);
                        pass.set_vertex_buffer(0, vertices.slice(..));
                        pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
                        for batch in &scene.batches {
                            if !batch.group.is_shroud()
                                || !self.visibility.shows_face(
                                    batch.group,
                                    self.cad_view_mode,
                                    scene.blade_count,
                                )
                                || batch.index_count == 0
                            {
                                continue;
                            }
                            let end = batch.index_start + batch.index_count;
                            pass.draw_indexed(batch.index_start..end, 0, 0..1);
                        }
                    }
                }
            }
            return Vec::new();
        }

        // Respaldo de malla procedural (modales de Material y Álabe).
        let mesh = self.mesh.as_ref().map(Arc::downgrade);
        let same_mesh = match (&resources.uploaded_mesh, &mesh) {
            (Some(a), Some(b)) => Weak::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same_mesh {
            resources.uploaded_mesh = mesh;
            resources.mesh_index_count = 0;
            resources.mesh_vertex_buffer = None;
            resources.mesh_index_buffer = None;
            resources.guide_buffers = [None, None];
            if let Some(mesh) = &self.mesh
                && !mesh.vertices.is_empty()
                && !mesh.indices.is_empty()
            {
                let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("hmflow_mesh_vertices"),
                    contents: bytemuck::cast_slice(&mesh.vertices),
                    usage: wgpu::BufferUsages::VERTEX,
                });
                let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("hmflow_mesh_indices"),
                    contents: bytemuck::cast_slice(&mesh.indices),
                    usage: wgpu::BufferUsages::INDEX,
                });
                resources.mesh_vertex_buffer = Some(vertex_buffer);
                resources.mesh_index_buffer = Some(index_buffer);
                resources.mesh_index_count = mesh.indices.len() as u32;
            }
        }
        if let (Some(end), Some(mesh)) = (self.edge_guides, &self.mesh) {
            let index = end as usize;
            if resources.guide_buffers[index].is_none() {
                let guides = &mesh.edge_guides[index];
                let segments: Vec<_> = [
                    (&guides.sections, SECTION_COLOR, 1.65),
                    (&guides.rounding, ROUNDING_COLOR, 2.25),
                ]
                .into_iter()
                .flat_map(|(segments, color, width)| {
                    let color = egui::Rgba::from(color).to_array();
                    segments.iter().map(move |&[start, end]| GuideSegment {
                        start: start.to_array(),
                        end: end.to_array(),
                        color,
                        width,
                    })
                })
                .collect();
                if !segments.is_empty() {
                    let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("hmflow_blade_guide_segments"),
                        contents: bytemuck::cast_slice(&segments),
                        usage: wgpu::BufferUsages::VERTEX,
                    });
                    resources.guide_buffers[index] = Some((buffer, segments.len() as u32));
                }
            }
        }
        Vec::new()
    }

    fn paint(
        &self,
        info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &egui_wgpu::CallbackResources,
    ) {
        let Some(resources) = resources.get::<SceneResources>() else {
            return;
        };
        let viewport = info.viewport_in_pixels();
        if viewport.width_px <= 0 || viewport.height_px <= 0 {
            return;
        }
        pass.set_viewport(
            viewport.left_px as f32,
            viewport.top_px as f32,
            viewport.width_px as f32,
            viewport.height_px as f32,
            0.0,
            1.0,
        );

        if self.cad_scene.is_some()
            && let Some(offscreen) = &resources.offscreen
        {
            pass.set_pipeline(&resources.composite_pipeline);
            pass.set_bind_group(0, &offscreen.composite_bind_group, &[]);
            pass.draw(0..3, 0..1);
            return;
        }

        pass.set_bind_group(0, &resources.bind_group, &[]);
        if self.show_grid {
            pass.set_pipeline(&resources.grid_pipeline);
            pass.set_vertex_buffer(0, resources.grid_vertex_buffer.slice(..));
            pass.draw(0..resources.grid_vertex_count, 0..1);
        }

        if let (Some(vertices), Some(indices)) =
            (&resources.mesh_vertex_buffer, &resources.mesh_index_buffer)
        {
            pass.set_pipeline(&resources.mesh_pipeline);
            pass.set_vertex_buffer(0, vertices.slice(..));
            pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
            let start = if self.blade_only {
                self.mesh.as_ref().map_or(0, |mesh| mesh.blade_index_start)
            } else {
                0
            };
            let start = start.min(resources.mesh_index_count);
            pass.draw_indexed(start..resources.mesh_index_count, 0, 0..1);
        }
        if let Some(end) = self.edge_guides
            && let Some((buffer, count)) = &resources.guide_buffers[end as usize]
        {
            pass.set_pipeline(&resources.guide_pipeline);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..6, 0..*count);
        }
    }
}

const UNIFORMS_WGSL: &str = r#"
struct Uniforms {
    view_proj: mat4x4<f32>,
    camera: vec4<f32>,
    viewport: vec4<f32>,
    highlight: vec4<u32>,
    visible_bits: array<vec4<u32>, 2>,
    blade_bits: vec4<u32>,
    passage_meta: vec4<f32>,
    clip_plane: vec4<f32>,
    visual_flags: vec4<f32>,
    passage_bins: array<vec4<f32>, 64>,
};
@group(0) @binding(0) var<uniform> uniforms: Uniforms;
"#;

const CAD_SHADER: &str = r#"
struct Uniforms {
    view_proj: mat4x4<f32>,
    camera: vec4<f32>,
    viewport: vec4<f32>,
    highlight: vec4<u32>,
    visible_bits: array<vec4<u32>, 2>,
    blade_bits: vec4<u32>,
    passage_meta: vec4<f32>,
    clip_plane: vec4<f32>,
    visual_flags: vec4<f32>,
    passage_bins: array<vec4<f32>, 64>,
};
@group(0) @binding(0) var<uniform> uniforms: Uniforms;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) group_id: u32,
    @location(4) is_wall: u32,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) @interpolate(flat) group_id: u32,
    @location(4) @interpolate(flat) is_wall: u32,
};

fn wrap_angle(a: f32) -> f32 {
    return atan2(sin(a), cos(a));
}

fn passage_margin(world: vec3<f32>) -> f32 {
    if (uniforms.passage_meta.x < 0.5) {
        return 1.0;
    }
    let axis_angle = uniforms.passage_meta.w;
    let u = length(world.xy) * cos(axis_angle) + world.z * sin(axis_angle);
    let u_min = uniforms.passage_meta.y;
    let u_max = uniforms.passage_meta.z;
    let span = max(u_max - u_min, 0.0001);
    let t = clamp((u - u_min) / span, 0.0, 1.0) * 63.0;
    let i0 = min(u32(floor(t)), 63u);
    let i1 = min(i0 + 1u, 63u);
    let frac = t - f32(i0);
    let b0 = uniforms.passage_bins[i0];
    let b1 = uniforms.passage_bins[i1];
    let center = b0.x + wrap_angle(b1.x - b0.x) * frac;
    let half_w = b0.y + (b1.y - b0.y) * frac;
    let theta = atan2(world.y, world.x);
    return half_w - abs(wrap_angle(theta - center));
}

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    var output: VertexOutput;
    output.clip_position = uniforms.view_proj * vec4<f32>(input.position, 1.0);
    output.world = input.position;
    output.normal = input.normal;
    output.color = input.color;
    output.group_id = input.group_id;
    output.is_wall = input.is_wall;
    return output;
}

fn shade_color(input: VertexOutput, front_facing: bool) -> vec3<f32> {
    let view = normalize(uniforms.camera.xyz - input.world);
    var normal = normalize(input.normal);
    if (dot(normal, view) < 0.0) {
        normal = -normal;
    }
    let key = normalize(vec3<f32>(0.45, 0.55, -0.80));
    let fill = normalize(vec3<f32>(-0.55, -0.30, -0.35));
    let diffuse = max(dot(normal, key), 0.0);
    let bounce = max(dot(normal, fill), 0.0) * 0.22;
    let rim = pow(1.0 - max(dot(normal, view), 0.0), 3.0) * 0.14;
    var shade = 0.38 + 0.70 * diffuse + bounce + rim;
    if (!front_facing) {
        shade = shade * 0.78;
    }

    var base = input.color.rgb;
    let selected = uniforms.highlight.x;
    let hovered = uniforms.highlight.y;
    if (input.group_id == selected) {
        base = mix(base, vec3<f32>(1.0, 0.84, 0.28), 0.58);
    } else if (input.group_id == hovered) {
        base = mix(base, vec3<f32>(0.68, 0.88, 1.0), 0.36);
    }
    return base * shade;
}

@fragment
fn fs_opaque(input: VertexOutput, @builtin(front_facing) front_facing: bool) -> @location(0) vec4<f32> {
    var clip_rim = 0.0;
    let clip_len = length(uniforms.clip_plane.xyz);
    if (clip_len > 0.5) {
        let sd = dot(uniforms.clip_plane.xyz, input.world) - uniforms.clip_plane.w;
        if (sd < 0.0) {
            discard;
        }
        clip_rim = 1.0 - smoothstep(0.0, 1.35, sd);
    }
    var cut_rim = 0.0;
    if (input.is_wall != 0u && uniforms.passage_meta.x > 0.5) {
        let m = passage_margin(input.world);
        if (m < 0.0) {
            discard;
        }
        cut_rim = 1.0 - smoothstep(0.0, 0.010, m);
    }
    var col = mix(shade_color(input, front_facing), vec3<f32>(0.16, 0.18, 0.22), cut_rim * 0.55);
    col = mix(col, vec3<f32>(1.0, 0.86, 0.36), clip_rim * 0.72);
    return vec4<f32>(col, 1.0);
}

struct OitOutput {
    @location(0) accum: vec4<f32>,
    @location(1) reveal: f32,
};

@fragment
fn fs_oit(input: VertexOutput, @builtin(front_facing) front_facing: bool) -> OitOutput {
    var clip_rim = 0.0;
    let clip_len = length(uniforms.clip_plane.xyz);
    if (clip_len > 0.5) {
        let sd = dot(uniforms.clip_plane.xyz, input.world) - uniforms.clip_plane.w;
        if (sd < 0.0) {
            discard;
        }
        clip_rim = 1.0 - smoothstep(0.0, 1.35, sd);
    }
    var cut_rim = 0.0;
    if (input.is_wall != 0u && uniforms.passage_meta.x > 0.5) {
        let m = passage_margin(input.world);
        if (m < 0.0) {
            discard;
        }
        cut_rim = 1.0 - smoothstep(0.0, 0.012, m);
    }
    let view = normalize(uniforms.camera.xyz - input.world);
    var normal = normalize(input.normal);
    if (dot(normal, view) < 0.0) {
        normal = -normal;
    }
    let fresnel = pow(1.0 - max(dot(normal, view), 0.0), 2.0);
    let base_alpha = uniforms.viewport.z;
    let selected = uniforms.highlight.x;
    let hovered = uniforms.highlight.y;
    var alpha = clamp(base_alpha + fresnel * 0.18 + cut_rim * 0.25 + clip_rim * 0.35, 0.06, 0.90);
    if (input.group_id == selected) {
        alpha = max(alpha, 0.52);
    } else if (input.group_id == hovered) {
        alpha = max(alpha, 0.38);
    }
    var rgb = mix(shade_color(input, front_facing), vec3<f32>(0.42, 0.84, 0.86), cut_rim * 0.45);
    rgb = mix(rgb, vec3<f32>(1.0, 0.88, 0.42), clip_rim * 0.65);
    let z = input.clip_position.z;
    let weight = alpha * clamp(10.0 / (0.00001 + pow(z * 1.5, 4.0)), 0.01, 3000.0);
    var out: OitOutput;
    out.accum = vec4<f32>(rgb * alpha * weight, alpha * weight);
    out.reveal = alpha;
    return out;
}
"#;

const COMPOSITE_SHADER: &str = r#"
@group(0) @binding(0) var scene_color: texture_2d<f32>;
@group(0) @binding(1) var oit_accum: texture_2d<f32>;
@group(0) @binding(2) var oit_reveal: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VertexOutput {
    let pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(3.0, 1.0),
        vec2<f32>(-1.0, 1.0),
    );
    let uv = array<vec2<f32>, 3>(
        vec2<f32>(0.0, 2.0),
        vec2<f32>(2.0, 0.0),
        vec2<f32>(0.0, 0.0),
    );
    return VertexOutput(vec4<f32>(pos[idx], 0.0, 1.0), uv[idx]);
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let opaque = textureSample(scene_color, samp, input.uv);
    let accum = textureSample(oit_accum, samp, input.uv);
    let reveal = clamp(textureSample(oit_reveal, samp, input.uv).r, 0.0, 1.0);
    let trans_a = 1.0 - reveal;
    let avg_rgb = accum.rgb / max(accum.a, 0.00001);
    let out_rgb = avg_rgb * trans_a + opaque.rgb * (1.0 - trans_a);
    let out_a = trans_a + opaque.a * (1.0 - trans_a);
    return vec4<f32>(out_rgb, out_a);
}
"#;

const CAD_EDGE_SHADER: &str = r#"
struct Uniforms {
    view_proj: mat4x4<f32>,
    camera: vec4<f32>,
    viewport: vec4<f32>,
    highlight: vec4<u32>,
    visible_bits: array<vec4<u32>, 2>,
    blade_bits: vec4<u32>,
    passage_meta: vec4<f32>,
    clip_plane: vec4<f32>,
    visual_flags: vec4<f32>,
    passage_bins: array<vec4<f32>, 64>,
};
@group(0) @binding(0) var<uniform> uniforms: Uniforms;

struct EdgeInstance {
    @location(0) start: vec3<f32>,
    @location(1) end: vec3<f32>,
    @location(2) group_a: u32,
    @location(3) group_b: u32,
    @location(4) blade: u32,
    @location(5) is_shroud: u32,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) world: vec3<f32>,
    @location(2) @interpolate(flat) clip_wall: u32,
};

fn wrap_angle(a: f32) -> f32 {
    return atan2(sin(a), cos(a));
}

fn inside_passage(world: vec3<f32>) -> bool {
    if (uniforms.passage_meta.x < 0.5) {
        return true;
    }
    let axis_angle = uniforms.passage_meta.w;
    let u = length(world.xy) * cos(axis_angle) + world.z * sin(axis_angle);
    let u_min = uniforms.passage_meta.y;
    let u_max = uniforms.passage_meta.z;
    let span = max(u_max - u_min, 0.0001);
    let t = clamp((u - u_min) / span, 0.0, 1.0) * 63.0;
    let i0 = min(u32(floor(t)), 63u);
    let i1 = min(i0 + 1u, 63u);
    let frac = t - f32(i0);
    let b0 = uniforms.passage_bins[i0];
    let b1 = uniforms.passage_bins[i1];
    let center = b0.x + wrap_angle(b1.x - b0.x) * frac;
    let half_w = b0.y + (b1.y - b0.y) * frac;
    let theta = atan2(world.y, world.x);
    return abs(wrap_angle(theta - center)) <= half_w;
}

fn is_group_visible(gid: u32) -> bool {
    if (gid >= 256u) {
        return false;
    }
    let word_idx = gid >> 5u;
    let bit = 1u << (gid & 31u);
    let vec_idx = word_idx >> 2u;
    let comp = word_idx & 3u;
    let v = uniforms.visible_bits[vec_idx];
    var word = v.x;
    if (comp == 1u) { word = v.y; }
    else if (comp == 2u) { word = v.z; }
    else if (comp == 3u) { word = v.w; }
    return (word & bit) != 0u;
}

fn is_blade_visible(blade: u32) -> bool {
    if (blade == 0u || blade > 128u) {
        return false;
    }
    let idx = blade - 1u;
    let word_idx = idx >> 5u;
    let bit = 1u << (idx & 31u);
    var word = uniforms.blade_bits.x;
    if (word_idx == 1u) { word = uniforms.blade_bits.y; }
    else if (word_idx == 2u) { word = uniforms.blade_bits.z; }
    else if (word_idx == 3u) { word = uniforms.blade_bits.w; }
    return (word & bit) != 0u;
}

@vertex
fn vs_main(edge: EdgeInstance, @builtin(vertex_index) i: u32) -> VertexOutput {
    if (edge.blade != 0u) {
        if (!is_group_visible(edge.group_a)) {
            return VertexOutput(vec4<f32>(0.0, 0.0, -2.0, 1.0), vec4<f32>(0.0), vec3<f32>(0.0), 0u);
        }
    } else {
        let vis_a = is_group_visible(edge.group_a);
        let vis_b = is_group_visible(edge.group_b);
        if (!vis_a && !vis_b) {
            return VertexOutput(vec4<f32>(0.0, 0.0, -2.0, 1.0), vec4<f32>(0.0), vec3<f32>(0.0), 0u);
        }
    }
    let a = uniforms.view_proj * vec4<f32>(edge.start, 1.0);
    let b = uniforms.view_proj * vec4<f32>(edge.end, 1.0);
    if (min(a.w, b.w) <= 0.0) {
        return VertexOutput(vec4<f32>(0.0, 0.0, -2.0, 1.0), vec4<f32>(0.0), vec3<f32>(0.0), 0u);
    }
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0)
    );
    let selected = uniforms.highlight.x;
    let is_iso = (edge.is_shroud & 2u) != 0u;
    let is_wire = (edge.is_shroud & 4u) != 0u;
    let is_shroud_only = (edge.is_shroud & 1u) != 0u;
    let is_sel = (!is_iso && !is_wire) && ((edge.group_a == selected) || (edge.group_b == selected));
    let shroud_trans = uniforms.viewport.w > 0.5 && is_shroud_only;
    let scale = max(uniforms.visual_flags.x, 0.4);
    var width = select(select(0.95, 0.75, shroud_trans), 1.8, is_sel) * scale;
    var color = select(
        select(
            vec4<f32>(0.10, 0.13, 0.17, 0.78),
            vec4<f32>(0.36, 0.78, 0.80, 0.34),
            shroud_trans
        ),
        vec4<f32>(1.0, 0.90, 0.42, 0.98),
        is_sel
    );
    if (is_iso) {
        width = 0.65 * scale;
        color = vec4<f32>(0.56, 0.86, 0.95, 0.55);
    } else if (is_wire) {
        width = 0.55 * scale;
        color = vec4<f32>(0.68, 0.76, 0.84, 0.45);
    }

    let viewport = max(uniforms.viewport.xy, vec2<f32>(1.0));
    let delta = (b.xy / b.w - a.xy / a.w) * viewport;
    let normal = vec2<f32>(-delta.y, delta.x) / max(length(delta), 0.0001);
    let corner = corners[i];
    let p = mix(a, b, corner.x);
    let world = mix(edge.start, edge.end, corner.x);
    let shift = normal * (corner.y * width) * p.w / viewport;
    let clip_wall = select(0u, 1u, edge.blade == 0u);
    let depth_bias = select(0.000045, 0.00003, is_iso || is_wire);
    return VertexOutput(vec4<f32>(p.xy + shift, p.z - depth_bias * p.w, p.w), color, world, clip_wall);
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    if (length(uniforms.clip_plane.xyz) > 0.5) {
        let sd = dot(uniforms.clip_plane.xyz, input.world) - uniforms.clip_plane.w;
        if (sd < 0.0) {
            discard;
        }
    }
    if (input.clip_wall != 0u && !inside_passage(input.world)) {
        discard;
    }
    return input.color;
}
"#;

const CAD_FIBER_SHADER: &str = r#"
struct Uniforms {
    view_proj: mat4x4<f32>,
    camera: vec4<f32>,
    viewport: vec4<f32>,
    highlight: vec4<u32>,
    visible_bits: array<vec4<u32>, 2>,
    blade_bits: vec4<u32>,
    passage_meta: vec4<f32>,
    clip_plane: vec4<f32>,
    visual_flags: vec4<f32>,
    passage_bins: array<vec4<f32>, 64>,
};
@group(0) @binding(0) var<uniform> uniforms: Uniforms;

struct FiberSegment {
    @location(0) start: vec3<f32>,
    @location(1) end: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) fiber_id: u32,
    @location(4) blade: u32,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) world: vec3<f32>,
};

fn is_curve_visible(bit_index: u32) -> bool {
    if (bit_index >= 128u) {
        return false;
    }
    let word_idx = bit_index >> 5u;
    let bit = 1u << (bit_index & 31u);
    var word = uniforms.blade_bits.x;
    if (word_idx == 1u) { word = uniforms.blade_bits.y; }
    else if (word_idx == 2u) { word = uniforms.blade_bits.z; }
    else if (word_idx == 3u) { word = uniforms.blade_bits.w; }
    return (word & bit) != 0u;
}

@vertex
fn vs_main(seg: FiberSegment, @builtin(vertex_index) i: u32) -> VertexOutput {
    if (!is_curve_visible(seg.blade)) {
        return VertexOutput(vec4<f32>(0.0, 0.0, -2.0, 1.0), vec4<f32>(0.0), vec3<f32>(0.0));
    }
    let a = uniforms.view_proj * vec4<f32>(seg.start, 1.0);
    let b = uniforms.view_proj * vec4<f32>(seg.end, 1.0);
    if (min(a.w, b.w) <= 0.0) {
        return VertexOutput(vec4<f32>(0.0, 0.0, -2.0, 1.0), vec4<f32>(0.0), vec3<f32>(0.0));
    }
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0)
    );
    let sel_fiber = uniforms.highlight.z;
    let hov_fiber = uniforms.highlight.w;
    let is_sel = seg.fiber_id == sel_fiber;
    let is_hov = seg.fiber_id == hov_fiber;
    let scale = max(uniforms.visual_flags.x, 0.4);
    let width = select(select(2.1, 3.0, is_hov), 3.6, is_sel) * scale;
    var color = seg.color;
    if (is_sel) {
        color = vec4<f32>(1.0, 0.95, 0.45, 1.0);
    } else if (is_hov) {
        color = vec4<f32>(mix(seg.color.rgb, vec3<f32>(1.0), 0.45), 1.0);
    }

    let viewport = max(uniforms.viewport.xy, vec2<f32>(1.0));
    let delta = (b.xy / b.w - a.xy / a.w) * viewport;
    let normal = vec2<f32>(-delta.y, delta.x) / max(length(delta), 0.0001);
    let corner = corners[i];
    let p = mix(a, b, corner.x);
    let world = mix(seg.start, seg.end, corner.x);
    let shift = normal * (corner.y * width) * p.w / viewport;
    // Ligero sesgo de profundidad para que las fibras sobre la superficie media se lean con nitidez.
    return VertexOutput(vec4<f32>(p.xy + shift, p.z - 0.00009 * p.w, p.w), color, world);
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    if (length(uniforms.clip_plane.xyz) > 0.5) {
        let sd = dot(uniforms.clip_plane.xyz, input.world) - uniforms.clip_plane.w;
        if (sd < 0.0) {
            discard;
        }
    }
    return input.color;
}
"#;

const GUIDE_SHADER: &str = r#"
struct Uniforms {
    view_proj: mat4x4<f32>,
    camera: vec4<f32>,
    viewport: vec4<f32>,
    highlight: vec4<u32>,
    visible_bits: array<vec4<u32>, 2>,
    blade_bits: vec4<u32>,
    passage_meta: vec4<f32>,
    clip_plane: vec4<f32>,
    visual_flags: vec4<f32>,
    passage_bins: array<vec4<f32>, 64>,
};
@group(0) @binding(0) var<uniform> uniforms: Uniforms;

struct Segment {
    @location(0) start: vec3<f32>,
    @location(1) end: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) width: f32,
};
struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_main(segment: Segment, @builtin(vertex_index) i: u32) -> VertexOutput {
    let a = uniforms.view_proj * vec4<f32>(segment.start, 1.0);
    let b = uniforms.view_proj * vec4<f32>(segment.end, 1.0);
    if min(a.w, b.w) <= 0.0 {
        return VertexOutput(vec4<f32>(0.0, 0.0, -1.0, 1.0), vec4<f32>(0.0));
    }
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0)
    );
    let viewport = max(uniforms.viewport.xy, vec2<f32>(1.0));
    let delta = (b.xy / b.w - a.xy / a.w) * viewport;
    let normal = vec2<f32>(-delta.y, delta.x) / max(length(delta), 0.0001);
    let corner = corners[i];
    let p = mix(a, b, corner.x);
    let shift = normal * (corner.y * segment.width) * p.w / viewport;
    return VertexOutput(vec4<f32>(p.xy + shift, p.z - 0.000035 * p.w, p.w), segment.color);
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    return input.color;
}
"#;

const GRID_SHADER: &str = r#"
struct Uniforms {
    view_proj: mat4x4<f32>,
    camera: vec4<f32>,
    viewport: vec4<f32>,
    highlight: vec4<u32>,
    visible_bits: array<vec4<u32>, 2>,
    blade_bits: vec4<u32>,
    passage_meta: vec4<f32>,
    clip_plane: vec4<f32>,
    visual_flags: vec4<f32>,
    passage_bins: array<vec4<f32>, 64>,
};
@group(0) @binding(0) var<uniform> uniforms: Uniforms;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    var output: VertexOutput;
    output.clip_position = uniforms.view_proj * vec4<f32>(input.position, 1.0);
    output.color = input.color;
    return output;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    return input.color;
}
"#;

const MESH_SHADER: &str = r#"
struct Uniforms {
    view_proj: mat4x4<f32>,
    camera: vec4<f32>,
    viewport: vec4<f32>,
    highlight: vec4<u32>,
    visible_bits: array<vec4<u32>, 2>,
    blade_bits: vec4<u32>,
    passage_meta: vec4<f32>,
    clip_plane: vec4<f32>,
    visual_flags: vec4<f32>,
    passage_bins: array<vec4<f32>, 64>,
};
@group(0) @binding(0) var<uniform> uniforms: Uniforms;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
};

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    var output: VertexOutput;
    output.clip_position = uniforms.view_proj * vec4<f32>(input.position, 1.0);
    output.world = input.position;
    output.normal = input.normal;
    output.color = input.color;
    return output;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let view = normalize(uniforms.camera.xyz - input.world);
    var normal = normalize(input.normal);
    if (dot(normal, view) < 0.0) {
        normal = -normal;
    }
    let key = normalize(vec3<f32>(0.45, 0.55, -0.80));
    let fill = normalize(vec3<f32>(-0.55, -0.30, -0.35));
    let diffuse = max(dot(normal, key), 0.0);
    let bounce = max(dot(normal, fill), 0.0) * 0.22;
    let rim = pow(1.0 - max(dot(normal, view), 0.0), 3.0) * 0.14;
    let shade = 0.38 + 0.70 * diffuse + bounce + rim;
    return vec4<f32>(input.color.rgb * shade, input.color.a);
}
"#;

#[allow(dead_code)]
const _KEEP_UNIFORMS_DOC: &str = UNIFORMS_WGSL;
