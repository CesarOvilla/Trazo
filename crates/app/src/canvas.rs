//! El lienzo en la GPU: una textura del dibujo compuesto con mipmaps, al día por tiles.
use crate::model::view::{View, Viewport};
use eframe::{
    egui::{self, Color32},
    egui_wgpu::{self, CallbackResources, CallbackTrait, RenderState},
    wgpu,
};
use rayon::prelude::*;
use std::sync::Arc;
use trazo_core::{Document, IRect, Px, TILE, composite_region};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Más grande que esto no cabe en una textura con los límites normales de la GPU.
pub const MAX_TEXTURE: i32 = 8192;

struct Art {
    texture: wgpu::Texture,
    /// Destino y origen de cada nivel a partir del 1.
    mips: Vec<(wgpu::TextureView, wgpu::BindGroup)>,
    view: wgpu::TextureView,
}

pub struct Canvas {
    rs: RenderState,
    pipeline: wgpu::RenderPipeline,
    mip_pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    mip_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// El lienzo y la vista previa: misma textura, distinta posición.
    uniforms: [wgpu::Buffer; 2],
    art: Option<Art>,
    /// Copia de lo que ya está en la textura. Los tiles compartidos se comparan por
    /// puntero, así que cualquier cambio se detecta solo y nada se olvida.
    shown: Option<Document>,
    mask: Option<Arc<Vec<u8>>>,
    mask_view: wgpu::TextureView,
    bind: [Option<wgpu::BindGroup>; 2],
    /// Tiles subidos en la última sincronización.
    pub uploaded: usize,
}

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            multisampled: false,
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
        },
        count: None,
    }
}
fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}
fn extent(w: i32, h: i32) -> wgpu::Extent3d {
    wgpu::Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 }
}

fn mask_texture(rs: &RenderState, w: i32, h: i32, data: &[u8]) -> wgpu::TextureView {
    let t = rs.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("selección"),
        size: extent(w, h),
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    rs.queue.write_texture(
        t.as_image_copy(),
        data,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w as u32), rows_per_image: None },
        extent(w, h),
    );
    t.create_view(&Default::default())
}

impl Canvas {
    pub fn new(rs: RenderState) -> Self {
        let d = &rs.device;
        let module = d.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("lienzo"),
            source: wgpu::ShaderSource::Wgsl(include_str!("canvas.wgsl").into()),
        });
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("lienzo"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture_entry(1),
                texture_entry(2),
                sampler_entry(3),
            ],
        });
        let mip_layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mipmaps"),
            entries: &[texture_entry(0), sampler_entry(1)],
        });
        let make = |bg: &wgpu::BindGroupLayout, entry: &str, format| {
            let pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[Some(bg)],
                immediate_size: 0,
            });
            d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline = make(&layout, "fs", rs.target_format);
        let mip_pipeline = make(&mip_layout, "fs_mip", FORMAT);
        let sampler = d.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let uniforms = [(); 2].map(|()| d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vista"),
            size: 80,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }));
        let mask_view = mask_texture(&rs, 1, 1, &[0]);
        Self {
            pipeline, mip_pipeline, layout, mip_layout, sampler, uniforms, mask_view, rs,
            art: None, shown: None, mask: None, bind: [None, None], uploaded: 0,
        }
    }

    /// Suelta la memoria de vídeo al cerrar el dibujo.
    pub fn clear(&mut self) {
        self.art = None;
        self.shown = None;
        self.bind = [None, None];
    }

    fn create_art(&self, w: i32, h: i32) -> Art {
        let levels = 32 - (w.max(h) as u32).leading_zeros();
        let texture = self.rs.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("dibujo"),
            size: extent(w, h),
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let level = |i| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: i,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        let mips = (1..levels)
            .map(|i| {
                let bind = self.rs.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &self.mip_layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&level(i - 1)) },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    ],
                });
                (level(i), bind)
            })
            .collect();
        let view = texture.create_view(&Default::default());
        Art { texture, mips, view }
    }

    /// Pone la textura al día. Todo lo que cambió desde el cuadro anterior va en una subida.
    pub fn sync(&mut self, doc: &Document) {
        let (w, h) = (doc.width(), doc.height());
        if self.art.is_none() || self.shown.as_ref().is_none_or(|s| (s.width(), s.height()) != (w, h)) {
            self.art = Some(self.create_art(w, h));
            self.shown = None;
            self.bind = [None, None];
        }
        let dirty = dirty_tiles(self.shown.as_ref(), doc);
        self.uploaded = dirty.len();
        if !dirty.is_empty()
            && let Some(art) = &self.art
        {
            let r = &doc.layers[0].raster;
            let tiles: Vec<((i32, i32), Vec<Px>)> =
                dirty.par_iter().flat_map_iter(|&(x, y)| composite_region(doc, r.tile_rect(x, y))).collect();
            let mut area = IRect::EMPTY;
            for ((tx, ty), px) in &tiles {
                let t = r.tile_rect(*tx, *ty);
                area = area.union(t);
                self.rs.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &art.texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d { x: t.x0 as u32, y: t.y0 as u32, z: 0 },
                        aspect: wgpu::TextureAspect::All,
                    },
                    px.as_flattened(),
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(TILE as u32 * 4),
                        rows_per_image: None,
                    },
                    extent(t.width(), t.height()),
                );
            }
            self.update_mips(art, area, w, h);
        }
        self.shown = Some(doc.clone());

        let sel = doc.selection.as_ref();
        let same = match (&self.mask, sel) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, &b.data),
            _ => false,
        };
        if !same {
            self.mask = sel.map(|m| m.data.clone());
            self.mask_view = match sel {
                Some(m) => mask_texture(&self.rs, m.w, m.h, &m.data),
                None => mask_texture(&self.rs, 1, 1, &[0]),
            };
            self.bind = [None, None];
        }
    }

    fn update_mips(&self, art: &Art, area: IRect, w: i32, h: i32) {
        let mut enc = self.rs.device.create_command_encoder(&Default::default());
        for (i, (dst, src)) in art.mips.iter().enumerate() {
            let k = 1 << (i + 1);
            let (mw, mh) = ((w / k).max(1), (h / k).max(1));
            let r = IRect::new(area.x0 / k - 2, area.y0 / k - 2, area.x1 / k + 3, area.y1 / k + 3)
                .intersect(IRect::new(0, 0, mw, mh));
            if r.is_empty() {
                continue;
            }
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mipmap"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: dst,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.mip_pipeline);
            pass.set_bind_group(0, src, &[]);
            pass.set_scissor_rect(r.x0 as u32, r.y0 as u32, r.width() as u32, r.height() as u32);
            pass.draw(0..3, 0..1);
        }
        self.rs.queue.submit([enc.finish()]);
    }

    /// Milisegundos que tarda la GPU en pintar el lienzo a `w`×`h`, sin presentarlo en la
    /// ventana. Distingue una escena pesada de una pantalla que hace esperar.
    pub fn measure(&self, w: u32, h: u32) -> Option<f32> {
        let bind = self.bind[0].as_ref()?;
        let d = &self.rs.device;
        let target = d.create_texture(&wgpu::TextureDescriptor {
            label: Some("medición"),
            size: extent(w as i32, h as i32),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.rs.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        const N: u32 = 20;
        d.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let t = std::time::Instant::now();
        for _ in 0..N {
            let mut enc = d.create_command_encoder(&Default::default());
            {
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: None,
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                    })],
                    ..Default::default()
                });
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, bind, &[]);
                pass.draw(0..3, 0..1);
            }
            self.rs.queue.submit([enc.finish()]);
            d.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        }
        Some(t.elapsed().as_secs_f32() * 1000.0 / N as f32)
    }

    /// Dibuja el lienzo en `rect`. `phase` mueve el contorno de la selección.
    pub fn paint(&mut self, painter: &egui::Painter, rect: egui::Rect, view: &View, vp: &Viewport, surround: Color32, phase: f32) {
        self.paint_slot(0, painter, rect, view, vp, surround, phase);
    }

    /// El dibujo completo en pequeño, sin el contorno de la selección.
    pub fn paint_mini(&mut self, painter: &egui::Painter, rect: egui::Rect, view: &View, vp: &Viewport, surround: Color32) {
        self.paint_slot(1, painter, rect, view, vp, surround, 0.0);
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_slot(&mut self, slot: usize, painter: &egui::Painter, rect: egui::Rect, view: &View, vp: &Viewport, surround: Color32, phase: f32) {
        let (Some(art), Some(doc)) = (&self.art, &self.shown) else { return };
        let size = (doc.width(), doc.height());
        let mut view = *view;
        // Al 100 % y sin giro, cada píxel del lienzo cae justo en uno de la pantalla.
        if view.scale == 1.0 && view.angle == 0.0 {
            let o = view.to_screen(vp, size, (0.0, 0.0));
            view.pan(o.0.round() - o.0, o.1.round() - o.1);
        }
        let o = view.to_canvas(vp, size, (0.0, 0.0));
        let x = view.to_canvas(vp, size, (1.0, 0.0));
        let y = view.to_canvas(vp, size, (0.0, 1.0));
        let s = surround.to_normalized_gamma_f32();
        let lod = (-view.scale.log2() - 0.3).clamp(0.0, art.mips.len() as f32);
        let data: [f32; 20] = [
            x.0 - o.0, y.0 - o.0, x.1 - o.1, y.1 - o.1,
            o.0, o.1, size.0 as f32, size.1 as f32,
            view.scale, vp.ppp, phase, f32::from(self.rs.target_format.is_srgb()),
            s[0], s[1], s[2], 1.0,
            f32::from(slot == 0 && self.mask.is_some()), lod, 0.0, 0.0,
        ];
        let bytes: Vec<u8> = data.iter().flat_map(|v| v.to_ne_bytes()).collect();
        self.rs.queue.write_buffer(&self.uniforms[slot], 0, &bytes);
        let bind = self.bind[slot].get_or_insert_with(|| {
            self.rs.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("lienzo"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.uniforms[slot].as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&art.view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&self.mask_view) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                ],
            })
        });
        let cb = Paint { pipeline: self.pipeline.clone(), bind: bind.clone() };
        painter.add(egui_wgpu::Callback::new_paint_callback(rect, cb));
    }
}

/// Tiles cuyo resultado compuesto pudo cambiar entre dos versiones del documento.
pub fn dirty_tiles(old: Option<&Document>, new: &Document) -> Vec<(i32, i32)> {
    let r = &new.layers[0].raster;
    let all = || r.tiles_in(r.bounds());
    let Some(old) = old else { return all() };
    let same_setup = (old.width(), old.height(), old.background) == (new.width(), new.height(), new.background)
        && old.layers.len() == new.layers.len()
        && old.layers.iter().zip(&new.layers).all(|(a, b)| {
            a.id == b.id && (a.visible, a.opacity, a.blend, a.clip, a.trace) == (b.visible, b.opacity, b.blend, b.clip, b.trace)
        });
    if !same_setup {
        return all();
    }
    let mut out = all();
    out.retain(|&(x, y)| {
        old.layers.iter().zip(&new.layers).any(|(a, b)| match (a.raster.tile(x, y), b.raster.tile(x, y)) {
            (None, None) => false,
            (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
            _ => true,
        })
    });
    out
}

struct Paint {
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
}
impl CallbackTrait for Paint {
    fn paint(&self, _: egui::PaintCallbackInfo, pass: &mut wgpu::RenderPass<'static>, _: &CallbackResources) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.draw(0..3, 0..1);
    }
}
