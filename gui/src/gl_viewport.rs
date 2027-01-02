//! Native OpenGL 3.3 (`eframe::egui_glow` + `glow`) 3D Optical Viewport Renderer.
//!
//! Pipeline (rendered into a dedicated 1280×720 linear RGBA8 + DEPTH24_STENCIL8 FBO):
//! 1. **Backdrop** — embedded 1280×720 indoor range plate (JPEG, ~45 KB) with camera-tied parallax for
//!    `Range Bay`, plus procedural daylight / sunset / night environments and the B-27 range target.
//! 2. **Real GTA VI Optic / Weapon Geometry (`GL_DEPTH_TEST`)** — decoded `.zft`/`.zdr` meshes loaded
//!    from the operator's own game files, with the procedural `mesh3d.rs` mesh as automatic fallback.
//!    Shaded by Cook-Torrance PBR (GGX specular, Schlick Fresnel, Smith geometry), an analytic studio
//!    IBL (no HDRI files), ACES filmic tone mapping and a subtle vignette.
//! 3. **Transparent Lens Pass** — depth-clipped lens glass with grazing-angle green/blue AR Fresnel
//!    tint, optical-infinity parallax, the live reticle texture and a 5-tap additive glow around it.
//! 4. **Blit** — sRGB gamma, studio vignette and optional rounded corners as the scene resolves into
//!    `egui`'s framebuffer (full-bleed, or bounded by `corner_radius_px`).

use std::sync::{Arc, Mutex};

use eframe::egui;
use eframe::egui_glow;
use eframe::glow::{self, HasContext as _};

use crate::mesh3d::{generate_optic_3d, Optic3dKind, FLOATS_PER_VERT};
use crate::viewport::{Backdrop, CamoUniforms};
use crate::zdr_loader::{try_real_optic, MAT_ANODIZED, MAT_GUNMETAL, MAT_LENS, MAT_POLYMER, VERT_FLOATS};

const FBO_W: i32 = 1280;
const FBO_H: i32 = 720;

/// Embedded, compressed indoor shooting range backdrop (see `tools/gen_range_backdrop.py`).
const RANGE_BACKDROP_JPG: &[u8] = include_bytes!("../assets/range_backdrop.jpg");

/// Target overall length (world units) for a real optic mesh, chosen so the optic reads at the same
/// apparent scale as the procedural housing while keeping the eye point outside the eyepiece.
const REAL_HOLO_LENGTH: f32 = 0.56;
const REAL_SCOPE_LENGTH: f32 = 1.55;

#[derive(Clone, Copy)]
pub struct GlSceneParams {
    pub kind: Optic3dKind,
    pub backdrop: Backdrop,
    pub yaw_rad: f32,
    pub pitch_rad: f32,
    pub gun_yaw_rad: f32,
    pub gun_pitch_rad: f32,
    pub cam_zoom: f32,
    /// Fraction of the inner lens diameter occupied by the full reticle UV (`[0..1]`), e.g. `1/3.0 = 0.3333`.
    /// For 3D sniper scopes (`is_magnified_scope == true`), this is `1.0 / 0.70` so the `0.15..0.85` crop fills the lens 1:1.
    pub reticle_lens_frac: f32,
    pub reticle_tex_id: Option<egui::TextureId>,
    pub is_holo_emissive: bool,
    pub holo_brightness: f32,
    pub clear_glass: bool,
    pub show_target: bool,
    pub target_scale: f32,
    pub corner_radius_px: f32,
    pub muzzle_flash: f32,
    /// Viewport width / height; drives the projection aspect so full-bleed canvases never stretch.
    pub aspect: f32,
    /// Optional live camo wrap (BesoSkins): sampled on paintable submeshes through their real UVs.
    pub camo: Option<CamoUniforms>,
}

pub struct GlOpticRenderer {
    inner: Mutex<Option<GpuResources>>,
}

struct GpuResources {
    fbo: glow::Framebuffer,
    color_tex: glow::Texture,

    bg_prog: glow::Program,
    mesh_prog: glow::Program,
    lens_prog: glow::Program,
    blit_prog: glow::Program,

    empty_vao: glow::VertexArray,

    cached_kind: Option<Optic3dKind>,
    cached_real: bool,
    housing_vao: glow::VertexArray,
    housing_vbo: glow::Buffer,
    housing_ebo: glow::Buffer,
    housing_idx_count: i32,

    lens_vao: glow::VertexArray,
    lens_vbo: glow::Buffer,
    lens_ebo: glow::Buffer,
    lens_idx_count: i32,

    /// Lens aperture half-extents (world X/Y) of whatever mesh is currently uploaded.
    lens_half: [f32; 2],
    /// Optical-axis Z of the lens plane in world space.
    lens_z: f32,

    bg_tex: glow::Texture,
    has_bg: bool,
    dummy_tex: glow::Texture,
}

impl GlOpticRenderer {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(None),
        })
    }

    pub fn paint_callback(self: &Arc<Self>, rect: egui::Rect, params: GlSceneParams) -> egui::PaintCallback {
        let renderer = Arc::clone(self);
        egui::PaintCallback {
            rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
                renderer.render_gl(info, painter, params);
            })),
        }
    }

    fn render_gl(&self, info: egui::PaintCallbackInfo, painter: &egui_glow::Painter, params: GlSceneParams) {
        let gl = painter.gl();
        let mut guard = match self.inner.lock() {
            Ok(g) => g,
            Err(_) => return,
        };

        unsafe {
            // Save minimal egui OpenGL state so we leave egui_glow untouched
            let mut prev_vp = [0i32; 4];
            let mut prev_sc = [0i32; 4];
            gl.get_parameter_i32_slice(glow::VIEWPORT, &mut prev_vp);
            gl.get_parameter_i32_slice(glow::SCISSOR_BOX, &mut prev_sc);
            let was_scissor = gl.is_enabled(glow::SCISSOR_TEST);
            let was_depth = gl.is_enabled(glow::DEPTH_TEST);
            let was_cull = gl.is_enabled(glow::CULL_FACE);
            let was_blend = gl.is_enabled(glow::BLEND);

            if guard.is_none() {
                match init_gpu_resources(gl) {
                    Ok(res) => *guard = Some(res),
                    Err(_) => return,
                }
            }
            let res = guard.as_mut().unwrap();
            ensure_optic_uploaded(gl, res, params.kind);

            // Compute camera & projection matrices
            let (_, _, _, _, eyebox_tightness, is_scope) = params.kind.optical_params();
            // Aperture extents and lens plane come from whichever mesh was uploaded
            // (real game optic or procedural fallback).
            let ap_rx = res.lens_half[0].max(0.02);
            let ap_ry = res.lens_half[1].max(0.02);
            let z_lens = res.lens_z;
            // Choose base camera distance + vertical FOV so at yaw=0, pitch=0, zoom=1.0,
            // the lens aperture spans the exact calibrated viewport fraction.
            let desired_screen_frac = if res.cached_real {
                if is_scope { 0.74 } else { 0.46 }
            } else if is_scope {
                0.86
            } else {
                (ap_rx * 2.0).clamp(0.36, 0.52)
            };
            let fov_y = 32.0_f32.to_radians();
            let tan_half = (fov_y * 0.5).tan();
            let base_eye_to_lens = ap_ry.max(ap_rx) / (desired_screen_frac * 0.5 * tan_half);
            let orbit_dist = (base_eye_to_lens + z_lens) / params.cam_zoom.clamp(0.55, 2.8);

            // Camera orbits by user inspection angle + subtle cheek-weld flex during recoil/sway
            let cam_yaw = params.yaw_rad + params.gun_yaw_rad * 0.28;
            let cam_pitch = params.pitch_rad + params.gun_pitch_rad * 0.32;
            let (sy, cy) = cam_yaw.sin_cos();
            let (sp, cp) = cam_pitch.sin_cos();
            let cam_pos = [orbit_dist * cp * sy, orbit_dist * sp, orbit_dist * cp * cy];

            // Optical center ray through the lens center `(0, 0, z_lens)` for damped collimated parallax
            let c_dx = -cam_pos[0];
            let c_dy = -cam_pos[1];
            let c_dz = (z_lens - cam_pos[2]).min(-0.15);
            let center_ang = [c_dx / (-c_dz), c_dy / (-c_dz)];
            // Damped parallax factor: keeps reticle & target locked together while drifting subtly across the glass
            // (at ±2° orbit the dot stays near center; at ±18–22° it reaches the inner bezel and clips naturally).
            let parallax_k: f32 = if is_scope { 0.16 } else { 0.22 };
            // Gun barrel movement (Sway & Fire recoil) shifts world/target off the bore axis while reticle stays centered
            let gun_aim = [params.gun_yaw_rad * 0.36, params.gun_pitch_rad * 0.36];

            let view = mat4_look_at(cam_pos, [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
            let proj = mat4_perspective(fov_y, params.aspect.max(0.1), 0.03, 80.0);
            let view_proj = mat4_mul(proj, view);
            let inv_view_proj = mat4_invert(view_proj).unwrap_or(MAT4_IDENTITY);

            let env_code: i32 = match params.backdrop {
                Backdrop::Concrete => 0,
                Backdrop::Daylight => 1,
                Backdrop::Sunset => 2,
                Backdrop::Night => 3,
            };

            // ================================================================
            // Render 3D scene into the linear 1280x720 offscreen FBO
            // ================================================================
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(res.fbo));
            gl.viewport(0, 0, FBO_W, FBO_H);
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::CULL_FACE);
            gl.depth_mask(true);
            gl.clear_color(0.043, 0.047, 0.062, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);

            // PASS 1: 3D World Backdrop + Distant 25m/50m Target Silhouette
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::BLEND);
            gl.use_program(Some(res.bg_prog));
            set_mat4(gl, res.bg_prog, "u_inv_vp", &inv_view_proj);
            set_vec3(gl, res.bg_prog, "u_cam_pos", cam_pos);
            set_vec2(gl, res.bg_prog, "u_center_ang", center_ang);
            set_f32(gl, res.bg_prog, "u_parallax_k", parallax_k);
            set_vec2(gl, res.bg_prog, "u_gun_aim", gun_aim);
            set_i32(gl, res.bg_prog, "u_env", env_code);
            set_i32(gl, res.bg_prog, "u_show_target", if params.show_target { 1 } else { 0 });
            set_f32(gl, res.bg_prog, "u_target_scale", params.target_scale);
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(res.bg_tex));
            set_i32(gl, res.bg_prog, "u_bg_tex", 1);
            set_i32(gl, res.bg_prog, "u_has_bg", if res.has_bg { 1 } else { 0 });
            set_f32(gl, res.bg_prog, "u_bg_par", 0.09);
            gl.bind_vertex_array(Some(res.empty_vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);

            // PASS 2: 3D Optic / Weapon Geometry (depth-tested Cook-Torrance PBR + analytic studio IBL)
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LESS);
            gl.depth_mask(true);
            gl.use_program(Some(res.mesh_prog));
            set_mat4(gl, res.mesh_prog, "u_vp", &view_proj);
            set_vec3(gl, res.mesh_prog, "u_cam_pos", cam_pos);
            set_i32(gl, res.mesh_prog, "u_env", env_code);
            set_f32(gl, res.mesh_prog, "u_muzzle_flash", params.muzzle_flash.clamp(0.0, 1.0));
            let camo_tex = params
                .camo
                .and_then(|c| painter.texture(c.tex_id))
                .unwrap_or(res.dummy_tex);
            gl.active_texture(glow::TEXTURE2);
            gl.bind_texture(glow::TEXTURE_2D, Some(camo_tex));
            set_i32(gl, res.mesh_prog, "u_camo_tex", 2);
            if let Some(c) = params.camo {
                set_i32(gl, res.mesh_prog, "u_has_camo", 1);
                set_vec2(gl, res.mesh_prog, "u_camo_scale", c.scale);
                set_f32(gl, res.mesh_prog, "u_camo_rot", c.rotation_rad);
                set_f32(gl, res.mesh_prog, "u_camo_contrast", c.contrast);
            } else {
                set_i32(gl, res.mesh_prog, "u_has_camo", 0);
                set_vec2(gl, res.mesh_prog, "u_camo_scale", [1.0, 1.0]);
                set_f32(gl, res.mesh_prog, "u_camo_rot", 0.0);
                set_f32(gl, res.mesh_prog, "u_camo_contrast", 1.0);
            }
            gl.bind_vertex_array(Some(res.housing_vao));
            gl.draw_elements(glow::TRIANGLES, res.housing_idx_count, glow::UNSIGNED_INT, 0);

            // PASS 3: Inner Glass Lens, Collimated Parallax Reticle, Bloom & Eyebox Shadow
            // Depth-tested against the 3D housing (front objective ring & inner barrel clip off-axis rays naturally!)
            // Uses premultiplied light-transport blending (`ONE, ONE_MINUS_SRC_ALPHA`) so glass AR sheen and
            // emissive laser/LED reticle bloom add pure light without dark gray alpha fringes!
            gl.depth_func(glow::LEQUAL);
            gl.depth_mask(false);
            gl.enable(glow::BLEND);
            gl.blend_func_separate(
                glow::ONE,
                glow::ONE_MINUS_SRC_ALPHA,
                glow::ONE,
                glow::ONE_MINUS_SRC_ALPHA,
            );
            gl.use_program(Some(res.lens_prog));
            set_mat4(gl, res.lens_prog, "u_vp", &view_proj);
            set_vec3(gl, res.lens_prog, "u_cam_pos", cam_pos);
            set_vec2(gl, res.lens_prog, "u_center_ang", center_ang);
            set_f32(gl, res.lens_prog, "u_parallax_k", parallax_k);
            set_i32(gl, res.lens_prog, "u_env", env_code);
            set_i32(gl, res.lens_prog, "u_is_holo", if params.is_holo_emissive { 1 } else { 0 });
            set_i32(gl, res.lens_prog, "u_clear_glass", if params.clear_glass { 1 } else { 0 });
            set_i32(gl, res.lens_prog, "u_is_scope", if is_scope { 1 } else { 0 });
            set_f32(gl, res.lens_prog, "u_holo_gain", params.holo_brightness);
            set_f32(gl, res.lens_prog, "u_eyebox_k", eyebox_tightness);
            set_vec2(gl, res.lens_prog, "u_lens_half", [ap_rx, ap_ry]);
            let bloom_px = if is_scope { 0.010 } else { 0.022 };
            set_vec2(gl, res.lens_prog, "u_bloom", [bloom_px, bloom_px]);

            // Collimated infinity angular half-width: at ADS (cam on +Z at base_eye_to_lens + z_lens),
            // a ray through the edge of the reticle (`r = ap_ry * reticle_lens_frac`) has tangent:
            // `tan_ret = (ap_ry * reticle_lens_frac) / base_eye_to_lens`.
            let ret_world_half = (ap_ry.max(ap_rx) * params.reticle_lens_frac).max(0.02);
            let ret_ang_tan = ret_world_half / base_eye_to_lens;
            set_f32(gl, res.lens_prog, "u_ret_tan", ret_ang_tan);

            let ret_gl_tex = params
                .reticle_tex_id
                .and_then(|id| painter.texture(id))
                .unwrap_or(res.dummy_tex);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(ret_gl_tex));
            set_i32(gl, res.lens_prog, "u_ret_tex", 0);

            gl.bind_vertex_array(Some(res.lens_vao));
            gl.draw_elements(glow::TRIANGLES, res.lens_idx_count, glow::UNSIGNED_INT, 0);

            // ================================================================
            // PASS 4: Resolve supersampled FBO into egui's target framebuffer
            // ================================================================
            gl.bind_framebuffer(glow::FRAMEBUFFER, painter.intermediate_fbo());
            let vp = info.viewport_in_pixels();
            let clip = info.clip_rect_in_pixels();
            gl.viewport(vp.left_px, vp.from_bottom_px, vp.width_px, vp.height_px);
            gl.enable(glow::SCISSOR_TEST);
            gl.scissor(clip.left_px, clip.from_bottom_px, clip.width_px, clip.height_px);
            gl.disable(glow::DEPTH_TEST);
            gl.depth_mask(true);
            gl.enable(glow::BLEND);
            gl.blend_func_separate(
                glow::SRC_ALPHA,
                glow::ONE_MINUS_SRC_ALPHA,
                glow::ONE,
                glow::ONE_MINUS_SRC_ALPHA,
            );

            gl.use_program(Some(res.blit_prog));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(res.color_tex));
            gl.generate_mipmap(glow::TEXTURE_2D);
            set_i32(gl, res.blit_prog, "u_fbo_tex", 0);
            set_vec2(gl, res.blit_prog, "u_size_px", [vp.width_px as f32, vp.height_px as f32]);
            set_f32(gl, res.blit_prog, "u_radius_px", params.corner_radius_px);
            gl.bind_vertex_array(Some(res.empty_vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);

            // Restore egui OpenGL state cleanly
            gl.bind_vertex_array(None);
            gl.use_program(None);
            gl.viewport(prev_vp[0], prev_vp[1], prev_vp[2], prev_vp[3]);
            gl.scissor(prev_sc[0], prev_sc[1], prev_sc[2], prev_sc[3]);
            if !was_scissor {
                gl.disable(glow::SCISSOR_TEST);
            }
            if was_depth {
                gl.enable(glow::DEPTH_TEST);
            } else {
                gl.disable(glow::DEPTH_TEST);
            }
            if was_cull {
                gl.enable(glow::CULL_FACE);
            } else {
                gl.disable(glow::CULL_FACE);
            }
            if was_blend {
                gl.enable(glow::BLEND);
            } else {
                gl.disable(glow::BLEND);
            }
        }
    }
}

unsafe fn init_gpu_resources(gl: &glow::Context) -> Result<GpuResources, String> {
    let fbo = gl.create_framebuffer()?;
    let color_tex = gl.create_texture()?;
    gl.bind_texture(glow::TEXTURE_2D, Some(color_tex));
    gl.tex_image_2d(
        glow::TEXTURE_2D,
        0,
        glow::RGBA8 as i32,
        FBO_W,
        FBO_H,
        0,
        glow::RGBA,
        glow::UNSIGNED_BYTE,
        glow::PixelUnpackData::Slice(None),
    );
    gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_MIN_FILTER,
        glow::LINEAR_MIPMAP_LINEAR as i32,
    );
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);

    let depth_rb = gl.create_renderbuffer()?;
    gl.bind_renderbuffer(glow::RENDERBUFFER, Some(depth_rb));
    gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH24_STENCIL8, FBO_W, FBO_H);

    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
    gl.framebuffer_texture_2d(
        glow::FRAMEBUFFER,
        glow::COLOR_ATTACHMENT0,
        glow::TEXTURE_2D,
        Some(color_tex),
        0,
    );
    gl.framebuffer_renderbuffer(
        glow::FRAMEBUFFER,
        glow::DEPTH_STENCIL_ATTACHMENT,
        glow::RENDERBUFFER,
        Some(depth_rb),
    );
    gl.bind_framebuffer(glow::FRAMEBUFFER, None);

    let dummy_tex = gl.create_texture()?;
    gl.bind_texture(glow::TEXTURE_2D, Some(dummy_tex));
    gl.tex_image_2d(
        glow::TEXTURE_2D,
        0,
        glow::RGBA8 as i32,
        1,
        1,
        0,
        glow::RGBA,
        glow::UNSIGNED_BYTE,
        glow::PixelUnpackData::Slice(Some(&[0, 0, 0, 0])),
    );

    // Embedded indoor shooting range plate: decoded once at GL init from the ~45 KB JPEG.
    let bg_tex = gl.create_texture()?;
    gl.bind_texture(glow::TEXTURE_2D, Some(bg_tex));
    let mut has_bg = false;
    if let Ok(img) = image::load_from_memory_with_format(RANGE_BACKDROP_JPG, image::ImageFormat::Jpeg) {
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA8 as i32,
            w as i32,
            h as i32,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(Some(&rgba)),
        );
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
        has_bg = true;
    } else {
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA8 as i32,
            1,
            1,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(Some(&[0, 0, 0, 255])),
        );
    }

    let bg_prog = compile_program(gl, FULLSCREEN_VERT, BG_FRAG)?;
    let mesh_prog = compile_program(gl, MESH_VERT, MESH_FRAG)?;
    let lens_prog = compile_program(gl, LENS_VERT, LENS_FRAG)?;
    let blit_prog = compile_program(gl, FULLSCREEN_VERT, BLIT_FRAG)?;

    let empty_vao = gl.create_vertex_array()?;

    // Both opaque geometry and lens glass share one 9-float (36 byte) indexed layout:
    // `pos.xyz, normal.xyz, uv.xy, mat`.
    let mesh_stride = (VERT_FLOATS * 4) as i32;
    let housing_vao = gl.create_vertex_array()?;
    let housing_vbo = gl.create_buffer()?;
    let housing_ebo = gl.create_buffer()?;
    gl.bind_vertex_array(Some(housing_vao));
    gl.bind_buffer(glow::ARRAY_BUFFER, Some(housing_vbo));
    gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(housing_ebo));
    gl.enable_vertex_attrib_array(0);
    gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, mesh_stride, 0);
    gl.enable_vertex_attrib_array(1);
    gl.vertex_attrib_pointer_f32(1, 3, glow::FLOAT, false, mesh_stride, 12);
    gl.enable_vertex_attrib_array(2);
    gl.vertex_attrib_pointer_f32(2, 2, glow::FLOAT, false, mesh_stride, 24);
    gl.enable_vertex_attrib_array(3);
    gl.vertex_attrib_pointer_f32(3, 1, glow::FLOAT, false, mesh_stride, 32);

    let lens_vao = gl.create_vertex_array()?;
    let lens_vbo = gl.create_buffer()?;
    let lens_ebo = gl.create_buffer()?;
    gl.bind_vertex_array(Some(lens_vao));
    gl.bind_buffer(glow::ARRAY_BUFFER, Some(lens_vbo));
    gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(lens_ebo));
    gl.enable_vertex_attrib_array(0);
    gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, mesh_stride, 0);
    gl.enable_vertex_attrib_array(1);
    gl.vertex_attrib_pointer_f32(1, 3, glow::FLOAT, false, mesh_stride, 12);
    gl.enable_vertex_attrib_array(2);
    gl.vertex_attrib_pointer_f32(2, 2, glow::FLOAT, false, mesh_stride, 24);
    gl.enable_vertex_attrib_array(3);
    gl.vertex_attrib_pointer_f32(3, 1, glow::FLOAT, false, mesh_stride, 32);
    gl.bind_vertex_array(None);
    gl.bind_buffer(glow::ARRAY_BUFFER, None);

    Ok(GpuResources {
        fbo,
        color_tex,
        bg_prog,
        mesh_prog,
        lens_prog,
        blit_prog,
        empty_vao,
        cached_kind: None,
        cached_real: false,
        housing_vao,
        housing_vbo,
        housing_ebo,
        housing_idx_count: 0,
        lens_vao,
        lens_vbo,
        lens_ebo,
        lens_idx_count: 0,
        lens_half: [0.2, 0.2],
        lens_z: 0.04,
        bg_tex,
        has_bg,
        dummy_tex,
    })
}

/// Shader-only material codes emitted by the procedural mesh generator after remapping.
const MAT_FIBER: f32 = 4.0;
const MAT_INNER: f32 = 5.0;

fn map_procedural_mat(old: f32) -> f32 {
    if old < 0.5 {
        MAT_ANODIZED
    } else if old < 1.5 {
        MAT_INNER
    } else if old < 2.5 {
        MAT_POLYMER
    } else if old < 3.5 {
        MAT_GUNMETAL
    } else {
        MAT_FIBER
    }
}

/// Rotates the Y-up asset frame into the renderer's optical-axis-Z frame and scales it:
/// `(x, y, z) -> ((y - cy) * s, (z - cz) * s, (x - cx) * s)` around the lens centre `c`.
fn real_to_world(p: [f32; 3], c: [f32; 3], s: f32) -> [f32; 3] {
    [(p[1] - c[1]) * s, (p[2] - c[2]) * s, (p[0] - c[0]) * s]
}

unsafe fn upload_mesh(
    gl: &glow::Context,
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    ebo: glow::Buffer,
    verts: &[f32],
    indices: &[u32],
) {
    gl.bind_vertex_array(Some(vao));
    gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
    let vbytes: &[u8] = if verts.is_empty() {
        &[]
    } else {
        std::slice::from_raw_parts(verts.as_ptr() as *const u8, verts.len() * 4)
    };
    gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, vbytes, glow::STATIC_DRAW);
    gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ebo));
    let ibytes: &[u8] = if indices.is_empty() {
        &[]
    } else {
        std::slice::from_raw_parts(indices.as_ptr() as *const u8, indices.len() * 4)
    };
    gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, ibytes, glow::STATIC_DRAW);
    gl.bind_vertex_array(None);
}

unsafe fn ensure_optic_uploaded(gl: &glow::Context, res: &mut GpuResources, kind: Optic3dKind) {
    // Magnified scopes use the high-segment calibrated circular scope mesh rather than the
    // game's 8-sided world-model tube so the reticle aligns 1:1 with a clean circular lens.
    let real = if kind.optical_params().5 {
        None
    } else {
        try_real_optic(kind)
    };
    let is_real = real.is_some();
    if res.cached_kind == Some(kind) && res.cached_real == is_real {
        return;
    }

    let mut housing_verts: Vec<f32>;
    let housing_indices: Vec<u32>;
    let mut lens_verts: Vec<f32>;
    let lens_indices: Vec<u32>;
    let lens_half: [f32; 2];
    let lens_z: f32;

    if let Some(mesh) = real {
        let is_scope = kind.optical_params().5;
        let target_len = if is_scope { REAL_SCOPE_LENGTH } else { REAL_HOLO_LENGTH };
        let raw_len = (mesh.max[0] - mesh.min[0]).abs().max(1e-4);
        let s = target_len / raw_len;
        let c = mesh.lens_center();

        housing_verts = Vec::with_capacity(mesh.verts.len() * VERT_FLOATS);
        for v in &mesh.verts {
            let p = real_to_world(v.pos, c, s);
            let n = norm3([v.normal[1], v.normal[2], v.normal[0]]);
            housing_verts.extend_from_slice(&[p[0], p[1], p[2], n[0], n[1], n[2], v.uv[0], v.uv[1], v.mat]);
        }
        housing_indices = mesh.indices.clone();

        lens_verts = Vec::with_capacity(mesh.lens_verts.len() * VERT_FLOATS);
        for v in &mesh.lens_verts {
            let p = real_to_world(v.pos, c, s);
            let n = norm3([v.normal[1], v.normal[2], v.normal[0]]);
            lens_verts.extend_from_slice(&[p[0], p[1], p[2], n[0], n[1], n[2], v.uv[0], v.uv[1], MAT_LENS]);
        }
        lens_indices = mesh.lens_indices.clone();

        let he = mesh.lens_half_extents();
        lens_half = if he[0] > 1e-5 && he[1] > 1e-5 {
            [he[0] * s, he[1] * s]
        } else {
            [
                ((mesh.max[1] - mesh.min[1]) * 0.5 * s).max(0.05),
                ((mesh.max[2] - mesh.min[2]) * 0.5 * s).max(0.05),
            ]
        };
        lens_z = 0.0;
    } else {
        let pair = generate_optic_3d(kind);
        let hv_count = pair.housing_verts.len() / FLOATS_PER_VERT;
        housing_verts = Vec::with_capacity(hv_count * VERT_FLOATS);
        for chunk in pair.housing_verts.chunks_exact(FLOATS_PER_VERT) {
            let n = norm3([chunk[3], chunk[4], chunk[5]]);
            housing_verts.extend_from_slice(&[
                chunk[0],
                chunk[1],
                chunk[2],
                n[0],
                n[1],
                n[2],
                0.0,
                0.0,
                map_procedural_mat(chunk[6]),
            ]);
        }
        housing_indices = (0..hv_count as u32).collect();

        let lv_count = pair.lens_verts.len() / 5;
        lens_verts = Vec::with_capacity(lv_count * VERT_FLOATS);
        for chunk in pair.lens_verts.chunks_exact(5) {
            lens_verts.extend_from_slice(&[
                chunk[0],
                chunk[1],
                chunk[2],
                0.0,
                0.0,
                1.0,
                chunk[3],
                chunk[4],
                MAT_LENS,
            ]);
        }
        lens_indices = (0..lv_count as u32).collect();

        let (ap_rx, ap_ry, z_plane, _, _, _) = kind.optical_params();
        lens_half = [ap_rx, ap_ry];
        lens_z = z_plane;
    }

    upload_mesh(gl, res.housing_vao, res.housing_vbo, res.housing_ebo, &housing_verts, &housing_indices);
    upload_mesh(gl, res.lens_vao, res.lens_vbo, res.lens_ebo, &lens_verts, &lens_indices);
    res.housing_idx_count = housing_indices.len() as i32;
    res.lens_idx_count = lens_indices.len() as i32;
    res.lens_half = lens_half;
    res.lens_z = lens_z;
    res.cached_kind = Some(kind);
    res.cached_real = is_real;
}

unsafe fn compile_program(gl: &glow::Context, vert_src: &str, frag_src: &str) -> Result<glow::Program, String> {
    let prog = gl.create_program()?;
    let vs = compile_shader(gl, glow::VERTEX_SHADER, vert_src)?;
    let fs = compile_shader(gl, glow::FRAGMENT_SHADER, frag_src)?;
    gl.attach_shader(prog, vs);
    gl.attach_shader(prog, fs);
    gl.link_program(prog);
    let ok = gl.get_program_link_status(prog);
    gl.detach_shader(prog, vs);
    gl.detach_shader(prog, fs);
    gl.delete_shader(vs);
    gl.delete_shader(fs);
    if !ok {
        let log = gl.get_program_info_log(prog);
        gl.delete_program(prog);
        return Err(log);
    }
    Ok(prog)
}

unsafe fn compile_shader(gl: &glow::Context, kind: u32, src: &str) -> Result<glow::Shader, String> {
    let sh = gl.create_shader(kind)?;
    gl.shader_source(sh, src);
    gl.compile_shader(sh);
    if !gl.get_shader_compile_status(sh) {
        let log = gl.get_shader_info_log(sh);
        gl.delete_shader(sh);
        return Err(log);
    }
    Ok(sh)
}

unsafe fn set_mat4(gl: &glow::Context, prog: glow::Program, name: &str, m: &[f32; 16]) {
    if let Some(loc) = gl.get_uniform_location(prog, name) {
        gl.uniform_matrix_4_f32_slice(Some(&loc), false, m);
    }
}

unsafe fn set_vec3(gl: &glow::Context, prog: glow::Program, name: &str, v: [f32; 3]) {
    if let Some(loc) = gl.get_uniform_location(prog, name) {
        gl.uniform_3_f32(Some(&loc), v[0], v[1], v[2]);
    }
}

unsafe fn set_vec2(gl: &glow::Context, prog: glow::Program, name: &str, v: [f32; 2]) {
    if let Some(loc) = gl.get_uniform_location(prog, name) {
        gl.uniform_2_f32(Some(&loc), v[0], v[1]);
    }
}

unsafe fn set_f32(gl: &glow::Context, prog: glow::Program, name: &str, v: f32) {
    if let Some(loc) = gl.get_uniform_location(prog, name) {
        gl.uniform_1_f32(Some(&loc), v);
    }
}

unsafe fn set_i32(gl: &glow::Context, prog: glow::Program, name: &str, v: i32) {
    if let Some(loc) = gl.get_uniform_location(prog, name) {
        gl.uniform_1_i32(Some(&loc), v);
    }
}

// ============================================================================
// Minimal Column-Major Mat4 Math (zero external crates)
// ============================================================================

const MAT4_IDENTITY: [f32; 16] = [
    1.0, 0.0, 0.0, 0.0,
    0.0, 1.0, 0.0, 0.0,
    0.0, 0.0, 1.0, 0.0,
    0.0, 0.0, 0.0, 1.0,
];

fn mat4_perspective(fov_y_rad: f32, aspect: f32, z_near: f32, z_far: f32) -> [f32; 16] {
    let f = 1.0 / (fov_y_rad * 0.5).tan();
    let nf = 1.0 / (z_near - z_far);
    [
        f / aspect, 0.0, 0.0, 0.0,
        0.0, f, 0.0, 0.0,
        0.0, 0.0, (z_far + z_near) * nf, -1.0,
        0.0, 0.0, (2.0 * z_far * z_near) * nf, 0.0,
    ]
}

fn mat4_look_at(eye: [f32; 3], center: [f32; 3], up: [f32; 3]) -> [f32; 16] {
    let f = norm3([center[0] - eye[0], center[1] - eye[1], center[2] - eye[2]]);
    let s = norm3([
        f[1] * up[2] - f[2] * up[1],
        f[2] * up[0] - f[0] * up[2],
        f[0] * up[1] - f[1] * up[0],
    ]);
    let u = [
        s[1] * f[2] - s[2] * f[1],
        s[2] * f[0] - s[0] * f[2],
        s[0] * f[1] - s[1] * f[0],
    ];
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    [
        s[0], u[0], -f[0], 0.0,
        s[1], u[1], -f[1], 0.0,
        s[2], u[2], -f[2], 0.0,
        -dot(s, eye), -dot(u, eye), dot(f, eye), 1.0,
    ]
}

fn norm3(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 1e-6 { [v[0] / l, v[1] / l, v[2] / l] } else { [0.0, 0.0, 1.0] }
}

fn mat4_mul(a: [f32; 16], b: [f32; 16]) -> [f32; 16] {
    let mut out = [0.0f32; 16];
    for c in 0..4 {
        for r in 0..4 {
            out[c * 4 + r] = a[r] * b[c * 4]
                + a[4 + r] * b[c * 4 + 1]
                + a[8 + r] * b[c * 4 + 2]
                + a[12 + r] * b[c * 4 + 3];
        }
    }
    out
}

fn mat4_invert(m: [f32; 16]) -> Option<[f32; 16]> {
    let mut inv = [0.0f32; 16];
    inv[0] = m[5] * m[10] * m[15] - m[5] * m[11] * m[14] - m[9] * m[6] * m[15]
        + m[9] * m[7] * m[14] + m[13] * m[6] * m[11] - m[13] * m[7] * m[10];
    inv[4] = -m[4] * m[10] * m[15] + m[4] * m[11] * m[14] + m[8] * m[6] * m[15]
        - m[8] * m[7] * m[14] - m[12] * m[6] * m[11] + m[12] * m[7] * m[10];
    inv[8] = m[4] * m[9] * m[15] - m[4] * m[11] * m[13] - m[8] * m[5] * m[15]
        + m[8] * m[7] * m[13] + m[12] * m[5] * m[11] - m[12] * m[7] * m[9];
    inv[12] = -m[4] * m[9] * m[14] + m[4] * m[10] * m[13] + m[8] * m[5] * m[14]
        - m[8] * m[6] * m[13] - m[12] * m[5] * m[10] + m[12] * m[6] * m[9];
    inv[1] = -m[1] * m[10] * m[15] + m[1] * m[11] * m[14] + m[9] * m[2] * m[15]
        - m[9] * m[3] * m[14] - m[13] * m[2] * m[11] + m[13] * m[3] * m[10];
    inv[5] = m[0] * m[10] * m[15] - m[0] * m[11] * m[14] - m[8] * m[2] * m[15]
        + m[8] * m[3] * m[14] + m[12] * m[2] * m[11] - m[12] * m[3] * m[10];
    inv[9] = -m[0] * m[9] * m[15] + m[0] * m[11] * m[13] + m[8] * m[1] * m[15]
        - m[8] * m[3] * m[13] - m[12] * m[1] * m[11] + m[12] * m[3] * m[9];
    inv[13] = m[0] * m[9] * m[14] - m[0] * m[10] * m[13] - m[8] * m[1] * m[14]
        + m[8] * m[2] * m[13] + m[12] * m[1] * m[10] - m[12] * m[2] * m[9];
    inv[2] = m[1] * m[6] * m[15] - m[1] * m[7] * m[14] - m[5] * m[2] * m[15]
        + m[5] * m[3] * m[14] + m[13] * m[2] * m[7] - m[13] * m[3] * m[6];
    inv[6] = -m[0] * m[6] * m[15] + m[0] * m[7] * m[14] + m[4] * m[2] * m[15]
        - m[4] * m[3] * m[14] - m[12] * m[2] * m[7] + m[12] * m[3] * m[6];
    inv[10] = m[0] * m[5] * m[15] - m[0] * m[7] * m[13] - m[4] * m[1] * m[15]
        + m[4] * m[3] * m[13] + m[12] * m[1] * m[7] - m[12] * m[3] * m[5];
    inv[14] = -m[0] * m[5] * m[14] + m[0] * m[6] * m[13] + m[4] * m[1] * m[14]
        - m[4] * m[2] * m[13] - m[12] * m[1] * m[6] + m[12] * m[2] * m[5];
    inv[3] = -m[1] * m[6] * m[11] + m[1] * m[7] * m[10] + m[5] * m[2] * m[11]
        - m[5] * m[3] * m[10] - m[9] * m[2] * m[7] + m[9] * m[3] * m[6];
    inv[7] = m[0] * m[6] * m[11] - m[0] * m[7] * m[10] - m[4] * m[2] * m[11]
        + m[4] * m[3] * m[10] + m[8] * m[2] * m[7] - m[8] * m[3] * m[6];
    inv[11] = -m[0] * m[5] * m[11] + m[0] * m[7] * m[9] + m[4] * m[1] * m[11]
        - m[4] * m[3] * m[9] - m[8] * m[1] * m[7] + m[8] * m[3] * m[5];
    inv[15] = m[0] * m[5] * m[10] - m[0] * m[6] * m[9] - m[4] * m[1] * m[10]
        + m[4] * m[2] * m[9] + m[8] * m[1] * m[6] - m[8] * m[2] * m[5];

    let det = m[0] * inv[0] + m[1] * inv[4] + m[2] * inv[8] + m[3] * inv[12];
    if det.abs() < 1e-8 {
        return None;
    }
    let inv_det = 1.0 / det;
    for v in &mut inv {
        *v *= inv_det;
    }
    Some(inv)
}

// ============================================================================
// GLSL 330 Core Shaders
// ============================================================================

const FULLSCREEN_VERT: &str = r#"#version 330 core
out vec2 v_uv;
void main() {
    vec2 pos = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
    v_uv = pos;
    gl_Position = vec4(pos * 2.0 - 1.0, 0.0, 1.0);
}
"#;

const BG_FRAG: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 frag_col;

uniform mat4 u_inv_vp;
uniform vec3 u_cam_pos;
uniform vec2 u_center_ang;
uniform float u_parallax_k;
uniform vec2 u_gun_aim;
uniform int u_env;
uniform int u_show_target;
uniform float u_target_scale;
uniform sampler2D u_bg_tex;
uniform int u_has_bg;
uniform float u_bg_par;

vec3 aces(vec3 x) {
    const float a = 2.51;
    const float b = 0.03;
    const float c = 2.43;
    const float d = 0.59;
    const float e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), 0.0, 1.0);
}

float hash(vec2 p) {
    p = fract(p * vec2(123.34, 456.21));
    p += dot(p, p + 45.32);
    return fract(p.x * p.y);
}

float vnoise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    vec2 u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash(i + vec2(0.0, 0.0)), hash(i + vec2(1.0, 0.0)), u.x),
        mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), u.x),
        u.y
    );
}

float fbm(vec2 p) {
    float v = 0.0;
    float a = 0.5;
    mat2 rot = mat2(0.80, -0.60, 0.60, 0.80);
    for (int i = 0; i < 5; i++) {
        v += a * vnoise(p);
        p = rot * p * 2.03 + vec2(17.1, 31.7);
        a *= 0.5;
    }
    return v;
}

float sdBox2(vec2 p, vec2 b, float r) {
    vec2 q = abs(p) - b + r;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

// Soft realistic palm tree silhouette (curved trunk + radial crown fronds in gentle DOF blur)
float palmSilhouette(vec2 uv, vec2 base, float h, float lean) {
    vec2 p = uv - base;
    float t = clamp(p.y / h, 0.0, 1.0);
    float trunk_x = lean * t * t * h;
    float trunk_w = mix(0.014, 0.005, t) * (h / 0.22);
    float trunk = (p.y >= 0.0 && p.y <= h) ? smoothstep(trunk_w + 0.004, trunk_w - 0.002, abs(p.x - trunk_x)) : 0.0;

    vec2 crown = p - vec2(trunk_x, h);
    float r = length(crown) / (h * 0.52);
    float ang = atan(crown.y, crown.x);
    // 9 drooping tropical palm fronds around the crown
    float frond_wave = cos(ang * 9.0 + sin(r * 3.4) * 1.1);
    float droop = 1.0 - smoothstep(0.15, 1.05, r + max(-crown.y, 0.0) * 1.4 - frond_wave * 0.16);
    float leaves = smoothstep(0.15, 0.65, frond_wave) * smoothstep(1.05, 0.18, r) * droop;
    return clamp(max(trunk, leaves), 0.0, 1.0);
}

// Realistic chamfered IPSC / USPSA cardboard silhouette SDF
float sdUspsaTorso(vec2 p) {
    // Upper head A/B box + neck + chamfered torso shoulders
    float head = sdBox2(p - vec2(0.0, 0.66), vec2(0.17, 0.20), 0.025);
    float neck = sdBox2(p - vec2(0.0, 0.43), vec2(0.11, 0.07), 0.01);
    vec2 tp = p - vec2(0.0, -0.14);
    float box = sdBox2(tp, vec2(0.46, 0.54), 0.03);
    // Shoulder 45-deg chamfers on upper corners of torso
    float ch = (abs(tp.x) + tp.y - 0.74) * 0.7071;
    float torso = max(box, ch);
    return min(head, min(neck, torso));
}

void main() {
    vec4 ndc_far = vec4(v_uv * 2.0 - 1.0, 1.0, 1.0);
    vec4 world_far = u_inv_vp * ndc_far;
    vec3 dir = normalize(world_far.xyz / world_far.w - u_cam_pos);

    // 3D world projection onto downrange bay plane at z = -12.0
    float t_plane = (-12.0 - u_cam_pos.z) / min(dir.z, -0.15);
    vec2 wp = u_cam_pos.xy + dir.xy * t_plane;
    // Angular view coordinates centered on the optical axis:
    // - Orbiting the camera applies realistic damped parallax matching the collimated reticle
    // - Gun sway / recoil (`u_gun_aim`) shifts the world & target off the bore axis
    vec2 ang_raw = dir.xy / max(-dir.z, 0.15);
    vec2 ang = (ang_raw - u_center_ang) + u_center_ang * u_parallax_k + u_gun_aim;
    float grain = (hash(v_uv * 960.0) - 0.5) * 0.016;

    // Embedded indoor range plate: linearized sRGB (already tone mapped offline) with subtle
    // camera-tied parallax, bypassing the procedural branches and ACES below.
    if (u_env == 0 && u_has_bg == 1) {
        vec2 tuv = vec2(v_uv.x, 1.0 - v_uv.y);
        tuv += vec2(-ang.x, ang.y) * u_bg_par;
        tuv = clamp(tuv, vec2(0.002), vec2(0.998));
        vec3 lin = pow(texture(u_bg_tex, tuv).rgb, vec3(2.2));
        frag_col = vec4(lin, 1.0);
        return;
    }

    vec3 col;
    if (u_env == 0) {
        // ====================================================================
        // 0 (fallback without embedded plate): GTA VI Indoor Concrete Range Bay
        // ====================================================================
        float ceil_line = 0.24;
        float floor_line = -0.25;
        if (ang.y > ceil_line) {
            // Dark acoustic steel ceiling baffles + recessed range light fixtures
            float rib = sin(wp.x * 5.5) * 0.5 + 0.5;
            col = vec3(0.07, 0.075, 0.088) * (0.75 + rib * 0.35);
            float lamp1 = exp(-length(vec2((ang.x + 0.13) * 4.5, (ang.y - 0.265) * 18.0)));
            float lamp2 = exp(-length(vec2((ang.x - 0.13) * 4.5, (ang.y - 0.265) * 18.0)));
            col += vec3(1.0, 0.96, 0.88) * (lamp1 + lamp2) * 0.75;
        } else if (ang.y < floor_line) {
            // Rubberized dark shooting lane floor + brass/concrete dust texture
            float depth_t = clamp((-ang.y + floor_line) * 4.5, 0.0, 1.0);
            float grit = fbm(wp * 4.2) * 0.07;
            float lane_line = smoothstep(0.012, 0.003, abs(abs(ang.x) - 0.26)) * 0.18;
            col = mix(vec3(0.14, 0.14, 0.15), vec3(0.07, 0.072, 0.08), depth_t) + grit;
            col += vec3(0.85, 0.68, 0.18) * lane_line * (1.0 - depth_t * 0.5);
        } else {
            // Poured architectural concrete backstop wall with mortar joints, pitting & dual floodlight cones
            vec2 block_uv = wp * vec2(0.55, 1.10);
            float row = floor(block_uv.y);
            block_uv.x += mod(row, 2.0) * 0.5;
            vec2 gv = abs(fract(block_uv) - 0.5);
            float mortar_x = smoothstep(0.478, 0.496, gv.x);
            float mortar_y = smoothstep(0.468, 0.494, gv.y);
            float mortar = max(mortar_x, mortar_y);

            float macro = fbm(wp * 1.15);
            float micro = fbm(wp * 7.8);
            float pits = smoothstep(0.74, 0.88, vnoise(wp * 26.0)) * 0.08;
            // Subtle downrange lead/carbon impact darkening near center berm
            float berm_wear = exp(-dot(ang * vec2(2.4, 3.2), ang * vec2(2.4, 3.2))) * 0.11;

            float base = 0.47 + (macro - 0.5) * 0.13 + (micro - 0.5) * 0.06 - mortar * 0.11 - pits - berm_wear;

            // Twin warm halogen/LED overhead floodlight pools + soft ambient bounce
            float cone1 = exp(-pow((ang.x + 0.13) * 3.4, 2.0)) * smoothstep(-0.30, 0.24, ang.y);
            float cone2 = exp(-pow((ang.x - 0.13) * 3.4, 2.0)) * smoothstep(-0.30, 0.24, ang.y);
            float top_ao = smoothstep(ceil_line, ceil_line - 0.045, ang.y);
            float bot_ao = smoothstep(floor_line, floor_line + 0.045, ang.y);
            float light = (0.54 + (cone1 + cone2) * 0.46) * (0.72 + 0.28 * top_ao * bot_ao);

            vec3 warm_concrete = mix(vec3(0.92, 0.91, 0.88), vec3(1.02, 0.98, 0.91), clamp(cone1 + cone2, 0.0, 1.0));
            col = warm_concrete * base * light + grain;
        }
    } else if (u_env == 1) {
        // ====================================================================
        // 1: Vice Beach Daylight — Rayleigh Sky, Volumetric Clouds, Ocean & Palms
        // ====================================================================
        float horizon = -0.035;
        vec2 sun_pos = vec2(0.22, 0.24);
        if (ang.y >= horizon) {
            float h = clamp((ang.y - horizon) * 2.6, 0.0, 1.0);
            // Rayleigh sky gradient + Mie sun haze
            vec3 zenith = vec3(0.18, 0.46, 0.84);
            vec3 horiz_sky = vec3(0.74, 0.88, 0.97);
            col = mix(horiz_sky, zenith, pow(h, 0.68));
            float sun_d = length(ang - sun_pos);
            col += vec3(1.0, 0.95, 0.84) * exp(-sun_d * 5.5) * 0.34;

            // Layered cumulus clouds lit from upper-right sun
            vec2 cuv = vec2(ang.x * 2.6 + 1.4, (ang.y - horizon) / max(h * 0.65 + 0.18, 0.15) * 0.9);
            float c1 = fbm(cuv * 1.8);
            float c2 = fbm(cuv * 1.8 + vec2(0.14, 0.11)); // offset toward sun for self-shadowing
            float density = smoothstep(0.47, 0.76, c1) * smoothstep(0.0, 0.12, ang.y - horizon);
            float sun_lit = clamp(0.55 + (c1 - c2) * 3.2, 0.25, 1.05);
            vec3 cloud_col = mix(vec3(0.60, 0.69, 0.80), vec3(1.0, 0.99, 0.97), sun_lit);
            col = mix(col, cloud_col, density * 0.88);

            // Distant pastel Ocean Drive Art-Deco mid-rise buildings along horizon
            float bx = floor(ang.x * 16.0);
            float bh = (0.025 + hash(vec2(bx, 4.0)) * 0.065) * step(0.28, hash(vec2(bx, 9.0)));
            if (ang.y - horizon < bh) {
                vec3 pastel = mix(vec3(0.84, 0.78, 0.75), vec3(0.74, 0.85, 0.88), hash(vec2(bx, 2.0)));
                // Atmospheric aerial perspective haze
                col = mix(pastel * 0.88, horiz_sky, 0.38);
            }

            // Tropical Vice Beach palm silhouettes framing left & right in soft bokeh
            float palms = palmSilhouette(ang, vec2(-0.23, horizon), 0.23, 0.22)
                        + palmSilhouette(ang, vec2(0.26, horizon), 0.20, -0.18)
                        + palmSilhouette(ang, vec2(-0.31, horizon), 0.16, 0.12);
            col = mix(col, vec3(0.16, 0.26, 0.20), clamp(palms, 0.0, 1.0) * 0.82);
        } else if (ang.y >= horizon - 0.038) {
            // Shimmering turquoise Atlantic Ocean strip + white sand beach bar
            float ot = (horizon - ang.y) / 0.038;
            if (ot < 0.62) {
                float wave = vnoise(vec2(ang.x * 65.0, ot * 45.0));
                col = mix(vec3(0.12, 0.62, 0.74), vec3(0.08, 0.48, 0.64), ot / 0.62) + wave * 0.06;
            } else {
                col = vec3(0.86, 0.81, 0.70) + (fbm(wp * 4.0) - 0.5) * 0.05;
            }
        } else {
            // Sun-bleached coastal concrete / asphalt promenade with perspective texture
            float gt = clamp((horizon - 0.038 - ang.y) * 3.4, 0.0, 1.0);
            vec2 puv = vec2(ang.x / max(gt + 0.12, 0.12), 1.0 / max(gt + 0.08, 0.08));
            float asph = fbm(puv * 3.2);
            col = mix(vec3(0.50, 0.51, 0.49), vec3(0.29, 0.30, 0.31), gt) + (asph - 0.5) * 0.06 + grain;
        }
    } else if (u_env == 2) {
        // ====================================================================
        // 2: Leonida Sunset — Vice City Skyline, Glowing Windows, Palms & Bay
        // ====================================================================
        float horizon = -0.05;
        vec2 sun_pos = vec2(-0.08, 0.035);
        if (ang.y >= horizon) {
            float h = clamp((ang.y - horizon) * 2.3, 0.0, 1.0);
            // Multi-stop Vice City twilight sky: golden amber -> hot coral-rose -> deep plum -> midnight indigo
            vec3 c_low = vec3(1.00, 0.56, 0.34);
            vec3 c_mid = vec3(0.88, 0.27, 0.52);
            vec3 c_hi  = vec3(0.16, 0.10, 0.29);
            col = (h < 0.36) ? mix(c_low, c_mid, h / 0.36) : mix(c_mid, c_hi, (h - 0.36) / 0.64);

            // Setting golden solar disc + atmospheric bloom
            float sun_d = length(ang - sun_pos);
            col += vec3(1.0, 0.78, 0.42) * exp(-sun_d * 6.5) * 0.52;
            col += vec3(1.0, 0.94, 0.78) * smoothstep(0.038, 0.026, sun_d) * 0.75;

            // Backlit sunset cloud bands streaked with coral & gold
            vec2 cuv = vec2(ang.x * 2.8 - 0.6, (ang.y - horizon) * 5.2);
            float cl = fbm(cuv);
            float band = smoothstep(0.48, 0.75, cl) * smoothstep(0.02, 0.14, h) * smoothstep(0.85, 0.25, h);
            vec3 rim_cloud = mix(vec3(0.24, 0.13, 0.30), vec3(1.0, 0.52, 0.44), clamp(1.1 - h * 1.4, 0.0, 1.0));
            col = mix(col, rim_cloud, band * 0.72);

            // Downtown Vice City high-rise skyline silhouette + lit window grids
            float col_id = floor(ang.x * 22.0);
            float has_b = step(0.18, hash(vec2(col_id, 1.3)));
            float bh = (0.04 + pow(hash(vec2(col_id, 5.7)), 1.5) * 0.145) * has_b;
            float bx_local = fract(ang.x * 22.0);
            float by_rel = ang.y - horizon;
            if (by_rel < bh && bx_local > 0.06 && bx_local < 0.94) {
                vec3 b_col = vec3(0.09, 0.07, 0.14);
                // Tiny glowing office/apartment window cells
                vec2 wcell = vec2(floor(bx_local * 7.0), floor(by_rel * 190.0));
                vec2 wfrac = fract(vec2(bx_local * 7.0, by_rel * 190.0));
                float win_on = step(0.64, hash(wcell + col_id * 13.7));
                float win_mask = step(0.22, wfrac.x) * step(wfrac.x, 0.78) * step(0.25, wfrac.y) * step(wfrac.y, 0.75);
                vec3 win_tint = mix(vec3(1.0, 0.74, 0.42), vec3(0.98, 0.42, 0.66), hash(wcell + 3.1));
                b_col += win_tint * win_on * win_mask * 0.55;
                col = mix(b_col, c_low * 0.45, 0.16);
            }

            // Causeway palm silhouettes against the sunset
            float palms = palmSilhouette(ang, vec2(-0.22, horizon), 0.24, 0.18)
                        + palmSilhouette(ang, vec2(0.24, horizon), 0.22, -0.20);
            col = mix(col, vec3(0.07, 0.05, 0.11), clamp(palms, 0.0, 1.0) * 0.92);
        } else {
            // Biscayne / Vice Bay twilight water reflecting the sunset & city lights
            float wt = clamp((horizon - ang.y) * 3.8, 0.0, 1.0);
            float ripple = sin((ang.y - horizon) * 260.0 + fbm(vec2(ang.x * 14.0, wt * 22.0)) * 6.0);
            vec3 water_base = mix(vec3(0.32, 0.16, 0.30), vec3(0.07, 0.06, 0.12), pow(wt, 0.65));
            float sun_path = exp(-abs(ang.x - sun_pos.x + ripple * 0.018) * 11.0) * (1.0 - wt * 0.7);
            col = water_base + vec3(1.0, 0.58, 0.36) * sun_path * (0.45 + 0.25 * ripple) + grain;
        }
    } else {
        // ====================================================================
        // 3: Night Street — Photorealistic Rain-Dampened Vice City Boulevard
        // ====================================================================
        float horizon = -0.025;
        if (ang.y >= horizon) {
            float h = clamp((ang.y - horizon) * 2.4, 0.0, 1.0);
            // Humid coastal night sky with warm city light-pollution dome & faint moonlit cloud strata
            vec3 sky_low = vec3(0.095, 0.090, 0.145);
            vec3 sky_hi  = vec3(0.018, 0.022, 0.046);
            col = mix(sky_low, sky_hi, pow(h, 0.62));

            // Soft drifting night clouds catching ambient city glow
            float ncloud = fbm(vec2(ang.x * 3.1 + 2.2, (ang.y - horizon) * 5.8));
            float cmask = smoothstep(0.46, 0.78, ncloud) * smoothstep(0.04, 0.25, h) * (1.0 - h * 0.6);
            col = mix(col, vec3(0.11, 0.11, 0.17), cmask * 0.55);

            // Distant skyline silhouette behind the avenue vanishing point
            float far_id = floor(ang.x * 28.0);
            float far_h = (0.025 + pow(hash(vec2(far_id, 3.1)), 1.6) * 0.085) * step(0.15, hash(vec2(far_id, 8.2)));
            float by = ang.y - horizon;
            if (by < far_h) {
                vec3 fb = vec3(0.030, 0.034, 0.052);
                vec2 fw = fract(vec2(ang.x * 112.0, by * 240.0));
                vec2 fwc = floor(vec2(ang.x * 112.0, by * 240.0));
                float lit = step(0.76, hash(fwc + far_id * 7.3))
                          * step(0.24, fw.x) * step(fw.x, 0.76) * step(0.28, fw.y) * step(fw.y, 0.72);
                vec3 wt = mix(vec3(0.95, 0.76, 0.48), vec3(0.72, 0.86, 1.0), hash(fwc + 1.9));
                fb += wt * lit * 0.42;
                col = mix(fb, sky_low * 0.7, 0.18);
            }

            // Left & right foreground boulevard building facades framing the street corridor
            float ax = abs(ang.x);
            if (ax > 0.105) {
                float side_sign = sign(ang.x);
                float facade_id = floor(ang.x * 11.0);
                float roof = 0.13 + hash(vec2(facade_id, 4.7)) * 0.17 + (ax - 0.105) * 0.55;
                if (by < roof) {
                    // Subtle concrete/stucco facade lit from below by streetlamps
                    float base_lit = exp(-by * 9.0) * 0.055;
                    vec3 wall = vec3(0.032, 0.036, 0.050) + vec3(0.95, 0.72, 0.44) * base_lit;

                    // Crisp architectural window grid (warm apartments + cool office floors)
                    vec2 wgrid = vec2(ang.x * 46.0, by * 96.0);
                    vec2 wc = floor(wgrid);
                    vec2 wf = fract(wgrid);
                    float wframe = step(0.22, wf.x) * step(wf.x, 0.78) * step(0.24, wf.y) * step(wf.y, 0.76);
                    float w_on = step(0.72, hash(wc + vec2(side_sign * 19.0, 5.1))) * step(0.025, by);
                    vec3 wcol = mix(vec3(1.0, 0.78, 0.46), vec3(0.66, 0.84, 1.0), hash(wc + 2.3));
                    wall += wcol * wframe * w_on * 0.48;

                    // Ground-floor warm/subtle storefront strip near street level
                    float shop = smoothstep(0.024, 0.008, by) * smoothstep(0.11, 0.14, ax);
                    vec3 shop_tint = (side_sign < 0.0) ? vec3(0.85, 0.58, 0.34) : vec3(0.32, 0.68, 0.88);
                    wall += shop_tint * shop * 0.22;

                    col = wall;
                }
            }

            // Subtle boulevard palm silhouettes on the sidewalk edges
            float palms = palmSilhouette(ang, vec2(-0.155, horizon), 0.17, 0.16)
                        + palmSilhouette(ang, vec2(0.165, horizon), 0.16, -0.15);
            col = mix(col, vec3(0.018, 0.022, 0.032), clamp(palms, 0.0, 1.0) * 0.88);

            // Receding realistic cobra-head streetlamps along both curbs (sharp bulbs + soft volumetric haze)
            for (int k = 0; k < 4; k++) {
                float d_t = float(k) / 3.0;
                float lx = mix(0.215, 0.062, pow(d_t, 0.78));
                float ly = horizon + mix(0.165, 0.036, pow(d_t, 0.82));
                float sz = mix(1.0, 0.38, d_t);
                for (int s = 0; s < 2; s++) {
                    float sx = (s == 0) ? -lx : lx;
                    // Slim vertical dark steel lamp pole
                    float pole_w = 0.0022 * sz;
                    if (ang.y < ly && abs(ang.x - sx * 1.08) < pole_w) {
                        col = mix(col, vec3(0.022, 0.025, 0.034), 0.75);
                    }
                    // Pinpoint bright LED/sodium bulb + natural inverse-square atmospheric halo
                    float ld = length((ang - vec2(sx, ly)) * vec2(1.0, 1.35)) / sz;
                    float core = exp(-ld * 180.0) * 1.25;
                    float halo = exp(-ld * 24.0) * 0.24;
                    float cone = exp(-abs(ang.x - sx) * (22.0 / sz)) * smoothstep(ly + 0.01, ly - 0.06 * sz, ang.y) * 0.045;
                    vec3 lamp_col = vec3(1.0, 0.82, 0.56);
                    col += lamp_col * (core + halo + cone);
                }
            }

            // Distant oncoming headlights & receding red taillights near the boulevard vanishing point
            vec2 car_l = vec2(-0.022, horizon + 0.007);
            vec2 car_r = vec2(-0.010, horizon + 0.007);
            vec2 tail_l = vec2(0.014, horizon + 0.008);
            vec2 tail_r = vec2(0.026, horizon + 0.008);
            col += vec3(0.95, 0.96, 1.0) * (exp(-length(ang - car_l) * 150.0) + exp(-length(ang - car_r) * 150.0)) * 0.75;
            col += vec3(1.0, 0.14, 0.12) * (exp(-length(ang - tail_l) * 145.0) + exp(-length(ang - tail_r) * 145.0)) * 0.72;
            col += vec3(1.0, 0.14, 0.12) * exp(-length(ang - vec2(0.020, horizon + 0.008)) * 34.0) * 0.14;
        } else {
            // Perspective-projected rain-dampened city avenue + curbs + specular puddle reflections
            float dy = max(horizon - ang.y, 0.003);
            float z_road = 0.22 / dy;               // perspective depth down the street
            float x_road = ang.x * z_road;          // lateral world coord on the road (-1..+1 = street lanes)
            float fog = 1.0 - exp(-z_road * 0.12);  // natural distance haze near horizon

            // Fine asphalt aggregate & rain puddle mask
            float grit = fbm(vec2(x_road * 6.5, z_road * 2.2));
            float micro = (hash(floor(vec2(x_road * 90.0, z_road * 45.0))) - 0.5) * 0.025;
            float wetness = smoothstep(0.36, 0.72, fbm(vec2(x_road * 1.4, z_road * 0.55)));

            float in_road = step(abs(x_road), 1.05);
            float curb = smoothstep(0.06, 0.015, abs(abs(x_road) - 1.06));

            // Base wet dark asphalt vs concrete sidewalk
            vec3 asphalt = vec3(0.036, 0.040, 0.052) + (grit - 0.5) * 0.022 + micro;
            vec3 sidewalk = vec3(0.062, 0.064, 0.074) + (grit - 0.5) * 0.024;
            col = mix(sidewalk, asphalt, in_road);
            col += vec3(0.05, 0.05, 0.055) * curb;

            // Perspective double-yellow center line + white shoulder lines
            float center_line = smoothstep(0.026, 0.010, abs(abs(x_road) - 0.032)) * in_road;
            float dash = step(0.38, fract(z_road * 0.65));
            float lane_mark = smoothstep(0.020, 0.008, abs(abs(x_road) - 0.54)) * dash * in_road;
            float edge_line = smoothstep(0.024, 0.010, abs(abs(x_road) - 0.96)) * in_road;
            col = mix(col, vec3(0.55, 0.42, 0.14), center_line * 0.52);
            col = mix(col, vec3(0.42, 0.44, 0.48), max(lane_mark, edge_line) * 0.36);

            // Realistic elongated vertical reflections of streetlamps & traffic on wet asphalt
            float shimmer = 0.72 + 0.28 * sin(z_road * 18.0 + grit * 9.0);
            vec3 refl = vec3(0.0);
            // Warm sodium/LED curb lamp reflection streaks
            float lamp_streak = exp(-abs(abs(x_road) - 0.88) * 5.2) * (0.45 + 0.55 * sin(z_road * 1.9));
            refl += vec3(1.0, 0.76, 0.44) * max(lamp_streak, 0.0) * 0.22;
            // Subtle cool/warm storefront spill near sidewalks
            refl += vec3(0.75, 0.48, 0.28) * exp(-abs(x_road + 1.15) * 3.8) * 0.14;
            refl += vec3(0.28, 0.62, 0.88) * exp(-abs(x_road - 1.15) * 3.8) * 0.14;
            // Distant headlight & red taillight wet-road streaks
            refl += vec3(0.88, 0.92, 1.0) * exp(-abs(x_road + 0.16) * 8.0) * exp(-dy * 9.0) * 0.24;
            refl += vec3(1.0, 0.14, 0.12) * exp(-abs(x_road - 0.20) * 8.0) * exp(-dy * 9.0) * 0.26;

            col += refl * (0.28 + 0.72 * wetness) * shimmer;
            col = mix(col, vec3(0.075, 0.075, 0.115), fog * 0.55) + grain;
        }
    }

    // ========================================================================
    // Realistic USPSA / Police B-27 Cardboard & Ink Range Target on Wood Stand
    // ========================================================================
    if (u_show_target == 1) {
        vec2 tp = ang / max(0.068 * u_target_scale, 0.01);

        // Environment lighting multiplier so the physical paper target reacts naturally to Night vs Sun
        vec3 env_light = vec3(0.95, 0.93, 0.88);
        if (u_env == 1) env_light = vec3(1.06, 1.03, 0.98);
        else if (u_env == 2) env_light = vec3(0.96, 0.68, 0.62);
        else if (u_env == 3) env_light = vec3(0.36, 0.42, 0.56);

        // Twin vertical pine wood target stand uprights behind bottom edge
        if (tp.y < -0.58 && tp.y > -1.85) {
            float post = smoothstep(0.048, 0.038, abs(abs(tp.x) - 0.29));
            vec3 wood = vec3(0.58, 0.43, 0.27) * (0.88 + vnoise(tp * vec2(35.0, 6.0)) * 0.22) * env_light;
            col = mix(col, wood, post);
        }

        float d_card = sdUspsaTorso(tp);
        // Subtle drop shadow onto wall/range behind target
        float shadow_a = smoothstep(0.08, -0.02, sdUspsaTorso(tp - vec2(0.022, -0.025))) * 0.32;
        col *= (1.0 - shadow_a * step(0.0, d_card));

        float card_a = smoothstep(0.012, -0.012, d_card);
        if (card_a > 0.002) {
            // Corrugated kraft cardboard base with horizontal flute ribs & fiber noise
            float flutes = sin(tp.y * 150.0) * 0.022;
            float fiber = (fbm(tp * 18.0) - 0.5) * 0.07;
            vec3 kraft = (vec3(0.76, 0.61, 0.43) + flutes + fiber) * env_light;

            // Printed matte charcoal-black B-27 center scoring silhouette inset inside cardboard
            float d_ink = max(d_card + 0.075, sdBox2(tp - vec2(0.0, -0.08), vec2(0.35, 0.44), 0.12));
            float head_ink = sdBox2(tp - vec2(0.0, 0.66), vec2(0.11, 0.13), 0.02);
            d_ink = min(d_ink, head_ink);
            float ink_a = smoothstep(0.010, -0.010, d_ink);
            vec3 charcoal = (vec3(0.12, 0.13, 0.15) + fiber * 0.3) * env_light;
            vec3 surf = mix(kraft, charcoal, ink_a * 0.94);

            // Crisp white B-27 concentric scoring rings (X, 10, 9, 8) + head A-zone box
            float r0 = length(tp * vec2(1.12, 0.92));
            float rings = smoothstep(0.009, 0.001, abs(r0 - 0.085))
                        + smoothstep(0.009, 0.001, abs(r0 - 0.175))
                        + smoothstep(0.009, 0.001, abs(r0 - 0.275))
                        + smoothstep(0.009, 0.001, abs(head_ink));
            surf = mix(surf, vec3(0.88, 0.89, 0.90) * env_light, clamp(rings, 0.0, 1.0) * 0.48 * ink_a);

            // High-vis 1-inch fluorescent orange adhesive bullseye paster dead center at (0, 0)
            float paster = smoothstep(0.032, 0.024, length(tp));
            surf = mix(surf, vec3(0.98, 0.34, 0.10) * max(env_light, vec3(0.55)), paster * 0.90);

            col = mix(col, surf, card_a);
        }
    }

    col = aces(col);
    frag_col = vec4(col, 1.0);
}
"#;

const MESH_VERT: &str = r#"#version 330 core
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_norm;
layout(location = 2) in vec2 a_uv;
layout(location = 3) in float a_mat;

uniform mat4 u_vp;

out vec3 v_wpos;
out vec3 v_wnorm;
out vec2 v_uv;
out float v_mat;

void main() {
    v_wpos = a_pos;
    v_wnorm = normalize(a_norm);
    v_uv = a_uv;
    v_mat = a_mat;
    gl_Position = u_vp * vec4(a_pos, 1.0);
}
"#;

const MESH_FRAG: &str = r#"#version 330 core
in vec3 v_wpos;
in vec3 v_wnorm;
in vec2 v_uv;
in float v_mat;
out vec4 frag_col;

uniform vec3 u_cam_pos;
uniform int u_env;
uniform float u_muzzle_flash;
uniform sampler2D u_camo_tex;
uniform int u_has_camo;
uniform vec2 u_camo_scale;
uniform float u_camo_rot;
uniform float u_camo_contrast;

const float PI = 3.14159265359;

float hash3(vec3 p) {
    p = fract(p * vec3(443.8975, 397.2973, 491.1871));
    p += dot(p.zxy, p.yxz + 19.19);
    return fract(p.x * p.y * p.z);
}

vec3 aces(vec3 x) {
    const float a = 2.51;
    const float b = 0.03;
    const float c = 2.43;
    const float d = 0.59;
    const float e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), 0.0, 1.0);
}

// ---------------------------------------------------------------------------
// Cook-Torrance BRDF: GGX specular, Schlick Fresnel, Smith geometry
// ---------------------------------------------------------------------------
float distributionGGX(float NdotH, float roughness) {
    float a = roughness * roughness;
    float a2 = a * a;
    float denom = NdotH * NdotH * (a2 - 1.0) + 1.0;
    return a2 / max(PI * denom * denom, 1e-6);
}

float geometrySchlickGGX(float NdotV, float roughness) {
    float r = roughness + 1.0;
    float k = (r * r) / 8.0;
    return NdotV / max(NdotV * (1.0 - k) + k, 1e-6);
}

float geometrySmith(float NdotV, float NdotL, float roughness) {
    return geometrySchlickGGX(NdotV, roughness) * geometrySchlickGGX(NdotL, roughness);
}

vec3 fresnelSchlick(float cosTheta, vec3 F0) {
    return F0 + (vec3(1.0) - F0) * pow(clamp(1.0 - cosTheta, 0.0, 1.0), 5.0);
}

vec3 fresnelSchlickRoughness(float cosTheta, vec3 F0, float roughness) {
    return F0 + (max(vec3(1.0 - roughness), F0) - F0) * pow(clamp(1.0 - cosTheta, 0.0, 1.0), 5.0);
}

// Karis' analytic split-sum environment BRDF approximation.
vec2 envBRDFApprox(float roughness, float NdotV) {
    const vec4 c0 = vec4(-1.0, -0.0275, -0.572, 0.022);
    const vec4 c1 = vec4(1.0, 0.0425, 1.04, -0.04);
    vec4 r = roughness * c0 + c1;
    float a004 = min(r.x * r.x, exp2(-9.28 * NdotV)) * r.x + r.y;
    return vec2(-1.04, 1.04) * a004 + r.zw;
}

vec3 directLight(vec3 N, vec3 V, vec3 L, vec3 radiance, vec3 albedo, vec3 F0, float metallic, float roughness) {
    float NdotL = max(dot(N, L), 0.0);
    if (NdotL <= 0.0) {
        return vec3(0.0);
    }
    float NdotV = max(dot(N, V), 0.001);
    vec3 H = normalize(V + L);
    float NdotH = max(dot(N, H), 0.0);
    float VdotH = max(dot(V, H), 0.0);
    float D = distributionGGX(NdotH, roughness);
    float G = geometrySmith(NdotV, NdotL, roughness);
    vec3 F = fresnelSchlick(VdotH, F0);
    vec3 spec = (D * G * F) / max(4.0 * NdotV * NdotL, 1e-4);
    vec3 kD = (vec3(1.0) - F) * (1.0 - metallic);
    return (kD * albedo / PI + spec) * radiance * NdotL;
}

// ---------------------------------------------------------------------------
// Analytic Studio IBL (no HDRI files): gradient dome + overhead softbox strip
// + rear rim strip, tinted per backdrop environment.
// ---------------------------------------------------------------------------
vec3 studioEnv(vec3 d, float rough, int env) {
    float h = clamp(d.y * 0.5 + 0.5, 0.0, 1.0);
    vec3 sky;
    vec3 ground;
    vec3 key_col;
    vec3 rim_col;
    if (env == 1) {
        sky = vec3(0.42, 0.58, 0.86);
        ground = vec3(0.26, 0.24, 0.20);
        key_col = vec3(3.4, 3.25, 3.0);
        rim_col = vec3(1.2, 1.8, 2.6);
    } else if (env == 2) {
        sky = vec3(0.58, 0.26, 0.42);
        ground = vec3(0.20, 0.11, 0.15);
        key_col = vec3(3.8, 2.0, 1.25);
        rim_col = vec3(2.6, 0.9, 1.3);
    } else if (env == 3) {
        sky = vec3(0.05, 0.08, 0.16);
        ground = vec3(0.025, 0.03, 0.045);
        key_col = vec3(0.9, 1.25, 2.0);
        rim_col = vec3(0.7, 1.4, 2.8);
    } else {
        sky = vec3(0.30, 0.32, 0.37);
        ground = vec3(0.14, 0.13, 0.12);
        key_col = vec3(3.1, 3.15, 3.3);
        rim_col = vec3(1.25, 1.5, 1.9);
    }
    vec3 col = mix(ground, sky, pow(h, 1.25));
    float lobe = clamp(0.06 + rough * rough * 1.1, 0.06, 1.0);
    vec3 sd_key = normalize(vec3(-0.38, 0.82, 0.42));
    vec3 sd_rim = normalize(vec3(0.66, 0.34, -0.67));
    float s_key = smoothstep(1.0 - lobe, 1.0, dot(d, sd_key));
    float s_rim = smoothstep(1.0 - lobe, 1.0, dot(d, sd_rim));
    float sharp = mix(1.25, 0.25, rough);
    col += key_col * s_key * sharp + rim_col * s_rim * sharp * 0.75;
    return col;
}

void main() {
    vec3 N = normalize(v_wnorm);
    vec3 V = normalize(u_cam_pos - v_wpos);
    float NdotV = dot(N, V);
    if (NdotV < 0.001) {
        N = -N;
        NdotV = max(dot(N, V), 0.001);
    }
    NdotV = max(NdotV, 0.001);

    // Glowing ACOG fiber-optic collector rod (procedural mat 4; emitted pre-tonemap)
    if (v_mat > 3.5 && v_mat < 4.5) {
        float fres = pow(1.0 - NdotV, 2.0);
        vec3 fiber = mix(vec3(1.15, 0.06, 0.03), vec3(1.6, 0.62, 0.18), fres);
        frag_col = vec4(aces(fiber), 1.0);
        return;
    }

    float grain_hi = hash3(floor(v_wpos * 240.0)) - 0.5;
    float grain_mid = sin(v_wpos.x * 190.0 + v_wpos.y * 165.0) * cos(v_wpos.z * 210.0) * 0.5;

    // Per-submesh PBR material table.
    // 0.0 anodized/paintable body, 1.0 gunmetal steel, 2.0 polymer/knurled,
    // 3.0 lens (handled in the transparent pass), 5.0 matte inner baffle.
    vec3 albedo;
    float metallic;
    float roughness;
    if (v_mat < 0.5) {
        albedo = vec3(0.082, 0.090, 0.112) + grain_hi * 0.008;
        metallic = 0.82;
        roughness = clamp(0.40 + grain_hi * 0.05, 0.05, 1.0);
        N = normalize(N + vec3(grain_hi, grain_mid, -grain_hi) * 0.04);
        if (u_has_camo == 1) {
            // Live camo wrap sampled through the mesh's real UV0 (BesoSkins).
            vec2 uv = v_uv - 0.5;
            float c = cos(u_camo_rot);
            float s = sin(u_camo_rot);
            uv = vec2(c * uv.x - s * uv.y, s * uv.x + c * uv.y) * u_camo_scale + 0.5;
            vec3 camo = pow(texture(u_camo_tex, uv).rgb, vec3(2.2));
            camo = clamp((camo - 0.5) * u_camo_contrast + 0.5, 0.0, 1.0);
            albedo = camo;
            metallic = 0.16;
            roughness = 0.50;
        }
    } else if (v_mat < 1.5) {
        albedo = vec3(0.30, 0.32, 0.35) + grain_hi * 0.02;
        metallic = 1.0;
        roughness = 0.30;
        N = normalize(N + vec3(grain_hi, 0.0, -grain_hi) * 0.035);
    } else if (v_mat < 2.5) {
        albedo = vec3(0.040, 0.043, 0.050) + grain_hi * 0.006;
        metallic = 0.0;
        roughness = 0.62;
        // Machined knurling on procedural turret dials / textured polymer grip.
        float ang = atan(v_wpos.z, v_wpos.x) * 42.0 + atan(v_wpos.y, v_wpos.z) * 24.0;
        N = normalize(N + vec3(cos(ang), 0.0, sin(ang)) * 0.12);
    } else if (v_mat < 3.5) {
        albedo = vec3(0.02, 0.02, 0.03);
        metallic = 0.0;
        roughness = 0.12;
    } else {
        albedo = vec3(0.018, 0.019, 0.024);
        metallic = 0.0;
        roughness = 0.92;
        float baffle = sin(v_wpos.z * 260.0) * 0.07;
        N = normalize(N + vec3(0.0, 0.0, baffle));
    }
    N = normalize(N);
    NdotV = max(dot(N, V), 0.001);

    vec3 F0 = mix(vec3(0.04), albedo, metallic);

    // Environment-matched direct key + rim radiance.
    vec3 key_col;
    vec3 rim_col;
    float key_i;
    float rim_i;
    if (u_env == 1) {
        key_col = vec3(1.05, 1.02, 0.96);
        rim_col = vec3(0.55, 0.74, 0.98);
        key_i = 3.1;
        rim_i = 1.35;
    } else if (u_env == 2) {
        key_col = vec3(1.08, 0.72, 0.54);
        rim_col = vec3(1.0, 0.44, 0.58);
        key_i = 3.0;
        rim_i = 1.5;
    } else if (u_env == 3) {
        key_col = vec3(0.48, 0.60, 0.85);
        rim_col = vec3(0.28, 0.54, 1.0);
        key_i = 2.2;
        rim_i = 1.6;
    } else {
        key_col = vec3(0.95, 0.96, 1.0);
        rim_col = vec3(0.42, 0.52, 0.68);
        key_i = 3.0;
        rim_i = 1.3;
    }

    vec3 L_key = normalize(vec3(-0.45, 0.72, 0.52));
    vec3 L_rim = normalize(vec3(0.65, 0.38, -0.65));
    vec3 Lo = directLight(N, V, L_key, key_col * key_i, albedo, F0, metallic, roughness)
            + directLight(N, V, L_rim, rim_col * rim_i, albedo, F0, metallic, roughness);

    // Analytic studio IBL: diffuse irradiance + specular prefilter with split-sum BRDF.
    vec3 R = reflect(-V, N);
    vec3 F_env = fresnelSchlickRoughness(NdotV, F0, roughness);
    vec2 ab = envBRDFApprox(roughness, NdotV);
    vec3 irradiance = studioEnv(N, 0.95, u_env);
    vec3 prefiltered = studioEnv(R, roughness, u_env);
    vec3 kD_env = (vec3(1.0) - F_env) * (1.0 - metallic);
    vec3 ambient = kD_env * albedo * irradiance * 0.55 + prefiltered * (F_env * ab.x + ab.y);
    ambient *= 0.85;

    // Warm orange-gold muzzle flash during Test Shot recoil kick.
    float fres = pow(1.0 - NdotV, 3.0);
    vec3 flash_light = vec3(0.0);
    if (u_muzzle_flash > 0.005) {
        float fwd = clamp(max(-N.z, 0.0) * 0.72 + max(N.y * 0.35, 0.0) + fres * 0.55, 0.0, 1.3);
        float att = (v_mat > 4.5) ? 0.15 : 0.62;
        flash_light = vec3(1.0, 0.56, 0.16) * (u_muzzle_flash * fwd * att);
    }

    // Cavity AO in lower mount crevices & rail slots.
    float cavity_ao = mix(0.80, 1.0, smoothstep(-0.55, 0.15, v_wpos.y + N.y * 0.22));
    vec3 color = (ambient + Lo) * cavity_ao + flash_light;
    frag_col = vec4(aces(color), 1.0);
}
"#;

const LENS_VERT: &str = r#"#version 330 core
layout(location = 0) in vec3 a_pos;

uniform mat4 u_vp;
uniform vec2 u_lens_half;

out vec3 v_wpos;
out vec2 v_luv;

void main() {
    v_wpos = a_pos;
    // Normalized aperture coordinates in [-1, 1]: the lens mesh (procedural or real) is
    // uploaded centred on the optical axis (0, 0, lens_z).
    v_luv = a_pos.xy / max(u_lens_half, vec2(1e-4));
    gl_Position = u_vp * vec4(a_pos, 1.0);
}
"#;

const LENS_FRAG: &str = r#"#version 330 core
in vec3 v_wpos;
in vec2 v_luv;
out vec4 frag_col;

uniform vec3 u_cam_pos;
uniform vec2 u_center_ang;
uniform float u_parallax_k;
uniform int u_env;
uniform int u_is_holo;
uniform int u_clear_glass;
uniform int u_is_scope;
uniform float u_holo_gain;
uniform float u_eyebox_k;
uniform float u_ret_tan;
uniform vec2 u_bloom;
uniform sampler2D u_ret_tex;

float hash(vec2 p) {
    return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453123);
}

void main() {
    // 1. Optical-Infinity Parallax:
    // At 0°/0° ADS, eye, lens center, reticle, and target align dead-center. Orbiting the camera
    // changes the view tangent `ray.xy / -ray.z`; the reticle UV shifts by that tangent times
    // its virtual infinity depth scale (`1 / u_ret_tan`), while the target backdrop shifts by the
    // damped factor, so the reticle stays locked to the target across grazing viewing angles.
    vec3 ray = normalize(v_wpos - u_cam_pos);
    vec2 view_tangent = ray.xy / max(-ray.z, 0.1);
    vec2 ang_xy = (view_tangent - u_center_ang) + u_center_ang * u_parallax_k;
    vec2 ret_uv = vec2(0.5 + ang_xy.x / (2.0 * u_ret_tan), 0.5 - ang_xy.y / (2.0 * u_ret_tan));

    // Physical optical light-transport accumulator (premultiplied: `final = emit + bg * trans`)
    float trans = 1.0;
    vec3 emit = vec3(0.0);

    // 2. Optional vanilla scope lens frost / grime behind ocular coating when Clear Glass is OFF
    if (u_is_scope == 1 && u_clear_glass == 0) {
        float r_norm = length(v_luv);
        float frost = clamp(smoothstep(0.42, 1.0, r_norm) * (0.28 + hash(floor(v_luv * 90.0)) * 0.12), 0.0, 0.55);
        trans *= (1.0 - frost);
        emit += vec3(0.24, 0.21, 0.18) * frost;
    }

    // 3. Focal-Plane Projected Reticle / Custom PNG (strictly inside [0..1], zero square border bleed!)
    // with a 5-tap additive glow (center + 4 cardinal taps) around the live reticle texture.
    if (ret_uv.x > 0.002 && ret_uv.x < 0.998 && ret_uv.y > 0.002 && ret_uv.y < 0.998) {
        vec4 rtex = texture(u_ret_tex, ret_uv);
        vec4 t0 = texture(u_ret_tex, clamp(ret_uv + vec2(u_bloom.x, 0.0), 0.001, 0.999));
        vec4 t1 = texture(u_ret_tex, clamp(ret_uv - vec2(u_bloom.x, 0.0), 0.001, 0.999));
        vec4 t2 = texture(u_ret_tex, clamp(ret_uv + vec2(0.0, u_bloom.y), 0.001, 0.999));
        vec4 t3 = texture(u_ret_tex, clamp(ret_uv - vec2(0.0, u_bloom.y), 0.001, 0.999));
        vec3 glow_rgb = (t0.rgb * t0.a + t1.rgb * t1.a + t2.rgb * t2.a + t3.rgb * t3.a) * 0.25;
        float glow_a = (t0.a + t1.a + t2.a + t3.a) * 0.25;
        if (u_is_holo == 1) {
            // Beam-splitter holographic / LED projection:
            // - Outer bloom halo adds pure emissive light (zero dark alpha border on PNGs or rings!)
            // - Dense core subtly compresses bright daylight sky so colors stay saturated in noon sun
            float env_boost = (u_env == 3) ? 1.24 : ((u_env == 1) ? 0.96 : 1.08);
            float ra = clamp(rtex.a, 0.0, 1.0);
            float core_occ = pow(ra, 1.75) * 0.68;
            trans *= (1.0 - core_occ);
            emit = emit * (1.0 - core_occ) + rtex.rgb * (ra * (0.94 + 0.16 * u_holo_gain) * env_boost);
            emit += glow_rgb * glow_a * (0.36 + 0.16 * u_holo_gain) * env_boost;
        } else {
            // 3D Sniper & Magnified Scope: crisp etched stadia + subtle additive bloom halo
            float ra = clamp(rtex.a, 0.0, 1.0);
            trans *= (1.0 - ra);
            emit = emit * (1.0 - ra) + rtex.rgb * ra;
            float lum = max(rtex.r, max(rtex.g, rtex.b));
            if (lum > 0.28 && ra > 0.15) {
                float env_glow = (u_env == 3) ? 0.30 : 0.16;
                emit += rtex.rgb * (ra * env_glow);
                emit += glow_rgb * glow_a * 0.55;
            }
        }
    }

    // 4. Curved Meniscus Glass Normal & Grazing-Angle Green/Blue AR Fresnel Coating
    vec3 N_glass = normalize(vec3(v_luv * 0.46, 1.0));
    vec3 V = -ray;
    float fres = pow(1.0 - max(dot(N_glass, V), 0.0), 3.0);
    float sheen_arc = pow(max(0.0, 1.0 - abs(v_luv.x * 0.72 + v_luv.y * 0.68 - 0.18) * 3.4), 2.2);

    // Anti-reflection multi-coating: emerald green near the center blending to cobalt blue at
    // grazing angles where the Fresnel reflection peaks.
    vec3 ar_green = vec3(0.10, 0.62, 0.34);
    vec3 ar_blue = vec3(0.12, 0.40, 0.90);
    vec3 ar_tint = mix(ar_green, ar_blue, clamp(fres * 1.4 + sheen_arc * 0.6 + 0.30, 0.0, 1.0));
    if (u_env == 2) {
        ar_tint = mix(ar_tint, vec3(0.92, 0.42, 0.52), 0.45); // Warm Vice Sunset reflection
    } else if (u_env == 1) {
        ar_tint = mix(ar_tint, vec3(0.20, 0.52, 0.86), 0.35);
    }
    emit += ar_tint * (0.020 + fres * 0.22 + sheen_arc * 0.06);

    // 5. Realistic Off-Axis Eyebox Scope Shadow (Lunar Exit-Pupil Vignette!)
    // Shifts opposite to camera off-axis angle and naturally occludes both world and reticle
    vec2 pupil_shift = (u_cam_pos.xy / max(u_cam_pos.z, 0.3)) * (1.35 * u_eyebox_k);
    float pupil_r = length(v_luv + pupil_shift);
    float shadow_start = (u_is_scope == 1) ? 0.76 : 0.88;
    float eyebox_shadow = smoothstep(shadow_start, 1.15, pupil_r);
    float rim_ao = smoothstep(0.87, 1.02, length(v_luv)) * 0.34;
    float dark_a = clamp(max(eyebox_shadow * 0.94, rim_ao), 0.0, 0.97);

    trans *= (1.0 - dark_a);
    emit = emit * (1.0 - dark_a) + vec3(0.014, 0.016, 0.022) * dark_a;

    frag_col = vec4(clamp(emit, 0.0, 1.0), clamp(1.0 - trans, 0.0, 1.0));
}
"#;

const BLIT_FRAG: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 frag_col;

uniform sampler2D u_fbo_tex;
uniform vec2 u_size_px;
uniform float u_radius_px;

void main() {
    // Signed distance to the rounded rect; radius <= 0.01 keeps the quad fully opaque
    // (full-bleed canvas behind the floating glass UI).
    float alpha = 1.0;
    if (u_radius_px > 0.01) {
        vec2 px = v_uv * u_size_px;
        vec2 half_sz = u_size_px * 0.5;
        vec2 q = abs(px - half_sz) - (half_sz - vec2(u_radius_px));
        float d = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - u_radius_px;
        alpha = clamp(0.5 - d, 0.0, 1.0);
    }
    // Linear scene (already ACES tone mapped) -> sRGB gamma + subtle studio vignette.
    vec3 lin = clamp(texture(u_fbo_tex, v_uv).rgb, 0.0, 1.0);
    vec3 col = pow(lin, vec3(1.0 / 2.2));
    vec2 vq = v_uv - 0.5;
    col *= clamp(1.0 - dot(vq, vq) * 0.42, 0.62, 1.0);
    frag_col = vec4(col, alpha);
}
"#;
