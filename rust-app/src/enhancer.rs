use crate::models::{EnhancePreset, FrameGenMode};
use eframe::egui;
use eframe::egui_glow::{self, glow};
use glow::HasContext as _;
use std::sync::{Arc, Mutex};
use std::time::Instant;

const VERT_SRC_330: &str = r#"#version 330 core
out vec2 v_uv;
void main() {
    // Fullscreen triangle covering clip space [-1, 1]
    vec2 pos = vec2(
        float((gl_VertexID & 1) << 2) - 1.0,
        float((gl_VertexID & 2) << 1) - 1.0
    );
    gl_Position = vec4(pos, 0.0, 1.0);
    // Flip V because RGBA video buffer starts at top-left
    v_uv = vec2((pos.x + 1.0) * 0.5, 1.0 - (pos.y + 1.0) * 0.5);
}
"#;

const FRAG_SRC_330: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 frag_color;

uniform sampler2D u_tex_curr;
uniform sampler2D u_tex_prev;
uniform vec2 u_texel_size;
uniform float u_deblock;
uniform float u_denoise;
uniform float u_sharpen;
uniform float u_anime_lines;
uniform float u_strength;
uniform int u_frame_gen;      // 0 = off, 1 = smooth blend, 2 = optical flow
uniform float u_interp_t;     // 0.0 = prev frame, 1.0 = curr frame

float luma(vec3 c) {
    return dot(c, vec3(0.2126, 0.7152, 0.0722));
}

// Compute a single Lucas-Kanade motion estimate at a given step scale (in texels).
vec2 lk_step(vec2 uv, vec2 ts, vec2 init_flow) {
    float sum_xx = 0.0;
    float sum_yy = 0.0;
    float sum_xy = 0.0;
    float sum_xt = 0.0;
    float sum_yt = 0.0;

    for (int j = -1; j <= 1; j++) {
        for (int i = -1; i <= 1; i++) {
            vec2 o = vec2(float(i), float(j)) * ts;
            vec2 p_uv = clamp(uv + o - init_flow * 0.5, vec2(0.0), vec2(1.0));
            vec2 c_uv = clamp(uv + o + init_flow * 0.5, vec2(0.0), vec2(1.0));

            float ip = luma(texture(u_tex_prev, p_uv).rgb);
            float ic = luma(texture(u_tex_curr, c_uv).rgb);
            float it = ic - ip;

            // Central difference over 2*ts -> divide by 2 for 1*ts units, averaged over prev+curr
            float dx_c = luma(texture(u_tex_curr, clamp(c_uv + vec2(ts.x, 0.0), 0.0, 1.0)).rgb)
                       - luma(texture(u_tex_curr, clamp(c_uv - vec2(ts.x, 0.0), 0.0, 1.0)).rgb);
            float dy_c = luma(texture(u_tex_curr, clamp(c_uv + vec2(0.0, ts.y), 0.0, 1.0)).rgb)
                       - luma(texture(u_tex_curr, clamp(c_uv - vec2(0.0, ts.y), 0.0, 1.0)).rgb);
            float dx_p = luma(texture(u_tex_prev, clamp(p_uv + vec2(ts.x, 0.0), 0.0, 1.0)).rgb)
                       - luma(texture(u_tex_prev, clamp(p_uv - vec2(ts.x, 0.0), 0.0, 1.0)).rgb);
            float dy_p = luma(texture(u_tex_prev, clamp(p_uv + vec2(0.0, ts.y), 0.0, 1.0)).rgb)
                       - luma(texture(u_tex_prev, clamp(p_uv - vec2(0.0, ts.y), 0.0, 1.0)).rgb);

            float dx = 0.25 * (dx_c + dx_p);
            float dy = 0.25 * (dy_c + dy_p);

            sum_xx += dx * dx;
            sum_yy += dy * dy;
            sum_xy += dx * dy;
            sum_xt += dx * it;
            sum_yt += dy * it;
        }
    }

    // Light regularization so real anime pans/motion stay crisp instead of damping to 0
    float reg = 0.0012;
    float a = sum_xx + reg;
    float d = sum_yy + reg;
    float b = sum_xy;
    float det = a * d - b * b;
    if (det < 1e-7) {
        return vec2(0.0);
    }

    float vx = -( d * sum_xt - b * sum_yt) / det;
    float vy = -(-b * sum_xt + a * sum_yt) / det;
    vec2 delta = vec2(vx, vy) * ts;

    float max_step = length(ts) * 5.0;
    float len = length(delta);
    if (len > max_step) {
        delta *= max_step / len;
    }
    return delta;
}

float scene_change_score() {
    float d = 0.0;
    const vec2 pts[5] = vec2[5](
        vec2(0.50, 0.50),
        vec2(0.22, 0.25),
        vec2(0.78, 0.25),
        vec2(0.22, 0.75),
        vec2(0.78, 0.75)
    );
    for (int i = 0; i < 5; i++) {
        vec3 p = texture(u_tex_prev, pts[i]).rgb;
        vec3 c = texture(u_tex_curr, pts[i]).rgb;
        d += abs(luma(c) - luma(p));
    }
    return d * 0.2;
}

vec3 sample_interp_raw(vec2 uv, float t, int mode, vec2 flow) {
    vec3 curr = texture(u_tex_curr, uv).rgb;
    if (mode == 0 || t >= 0.995) {
        return curr;
    }
    vec3 prev = texture(u_tex_prev, uv).rgb;
    if (t <= 0.005) {
        return prev;
    }
    if (mode == 1) {
        return mix(prev, curr, t);
    }
    vec2 uv_p = clamp(uv - flow * t, vec2(0.0), vec2(1.0));
    vec2 uv_c = clamp(uv + flow * (1.0 - t), vec2(0.0), vec2(1.0));
    return mix(texture(u_tex_prev, uv_p).rgb, texture(u_tex_curr, uv_c).rgb, t);
}

vec3 compute_motion_base(vec2 uv, vec2 ts, float t, int mode, out vec2 out_flow, out int out_mode) {
    out_flow = vec2(0.0);
    out_mode = mode;

    vec3 curr = texture(u_tex_curr, uv).rgb;
    if (mode == 0 || t >= 0.995) {
        out_mode = 0;
        return curr;
    }

    vec3 prev = texture(u_tex_prev, uv).rgb;
    if (t <= 0.005) {
        return prev;
    }

    float cut = scene_change_score();
    if (cut > 0.26) {
        out_mode = 0;
        return curr;
    }

    if (mode == 1) {
        float local_diff = length(curr - prev);
        float blend_w = t * (1.0 - smoothstep(0.50, 0.98, local_diff) * 0.45);
        return mix(prev, curr, clamp(blend_w, 0.0, 1.0));
    }

    // Mode 2: Two-stage coarse-to-fine Lucas-Kanade optical flow
    vec2 flow = lk_step(uv, ts * 3.0, vec2(0.0));
    flow += lk_step(uv, ts * 1.25, flow);

    float max_flow = length(ts) * 14.0;
    float flen = length(flow);
    if (flen > max_flow) {
        flow *= max_flow / flen;
    }
    out_flow = flow;

    vec2 uv_p = clamp(uv - flow * t, vec2(0.0), vec2(1.0));
    vec2 uv_c = clamp(uv + flow * (1.0 - t), vec2(0.0), vec2(1.0));

    vec3 wp = texture(u_tex_prev, uv_p).rgb;
    vec3 wc = texture(u_tex_curr, uv_c).rgb;
    vec3 warped = mix(wp, wc, t);

    float warp_err = length(wc - wp);
    float raw_err = length(curr - prev);
    vec3 nearest = (t < 0.5) ? prev : curr;
    vec3 blended = mix(prev, curr, t);

    float use_flow = 1.0 - smoothstep(0.22, 0.65, warp_err);
    float beat_raw = smoothstep(-0.02, 0.08, raw_err - warp_err);
    vec3 result = mix(blended, warped, clamp(max(use_flow, beat_raw) * 0.95, 0.0, 1.0));

    float hard_cut = smoothstep(0.60, 1.05, min(warp_err, raw_err));
    return mix(result, nearest, hard_cut);
}

// Fast edge-preserving bilateral denoise + adaptive compression deblock.
// Always runs on the active (possibly interpolated) frame so filters work WITH 144Hz mode!
vec3 filter_clean(vec2 uv, vec2 ts, vec3 center, float deblock, float denoise, float t, int fg_mode, vec2 flow) {
    float c_l = luma(center);
    vec3 acc = center;
    float w_sum = 1.0;

    const vec2 offsets[8] = vec2[8](
        vec2(-1.0,  0.0), vec2( 1.0,  0.0),
        vec2( 0.0, -1.0), vec2( 0.0,  1.0),
        vec2(-1.0, -1.0), vec2( 1.0, -1.0),
        vec2(-1.0,  1.0), vec2( 1.0,  1.0)
    );

    float sigma_range = mix(0.025, 0.120, clamp(denoise, 0.0, 1.0));
    float inv_2sr2 = 0.5 / (sigma_range * sigma_range);

    for (int i = 0; i < 8; i++) {
        vec2 o = offsets[i];
        vec3 s = sample_interp_raw(uv + o * ts, t, fg_mode, flow);
        vec3 diff = s - center;
        float dist_c = dot(diff, diff);
        float spatial = (i < 4) ? 0.90 : 0.55;
        float w = spatial * exp(-dist_c * inv_2sr2);
        acc += s * w;
        w_sum += w;
    }

    vec3 denoised = acc / w_sum;

    if (deblock > 0.001) {
        vec3 b_acc = denoised;
        float b_w = 1.0;
        float b_sigma = mix(0.020, 0.075, clamp(deblock, 0.0, 1.0));
        float inv_2bs2 = 0.5 / (b_sigma * b_sigma);

        const vec2 b_off[4] = vec2[4](
            vec2(-2.0,  0.0), vec2( 2.0,  0.0),
            vec2( 0.0, -2.0), vec2( 0.0,  2.0)
        );
        for (int i = 0; i < 4; i++) {
            vec3 s = sample_interp_raw(uv + b_off[i] * ts, t, fg_mode, flow);
            float dl = luma(s) - c_l;
            float dc = dot(s - center, s - center);
            float w = 0.70 * exp(-(dc + dl * dl * 1.4) * inv_2bs2);
            b_acc += s * w;
            b_w += w;
        }
        vec3 deblocked = b_acc / b_w;
        denoised = mix(denoised, deblocked, clamp(deblock * 0.90, 0.0, 0.95));
    }

    return mix(center, denoised, clamp(max(denoise, deblock), 0.0, 1.0));
}

// Noticeable yet clean AMD CAS + micro-detail sharpening with ringing guard.
vec3 apply_sharpen(vec2 uv, vec2 ts, vec3 center_clean, float sharpen, float t, int fg_mode, vec2 flow) {
    vec3 n = sample_interp_raw(uv + vec2( 0.0, -ts.y), t, fg_mode, flow);
    vec3 s = sample_interp_raw(uv + vec2( 0.0,  ts.y), t, fg_mode, flow);
    vec3 w = sample_interp_raw(uv + vec2(-ts.x,  0.0), t, fg_mode, flow);
    vec3 e = sample_interp_raw(uv + vec2( ts.x,  0.0), t, fg_mode, flow);

    vec3 avg = 0.25 * (n + s + w + e);
    vec3 mn = min(min(n, s), min(w, e));
    mn = min(mn, center_clean);
    vec3 mx = max(max(n, s), max(w, e));
    mx = max(mx, center_clean);

    // Adaptive contrast headroom (less sharpening on near-black/white clipping)
    vec3 amp = clamp(min(mn, 1.0 - mx) / max(mx, vec3(0.0001)), 0.0, 1.0);
    amp = sqrt(amp);

    // High-pass detail boost + adaptive clamp (clearly visible without white halos)
    vec3 detail = center_clean - avg;
    vec3 sharpened = center_clean + detail * (sharpen * 1.85 * mix(vec3(0.45), vec3(1.0), amp));

    // Allow very slight controlled overshoot near real edges so lines pop crisply
    vec3 pad = vec3(0.03 * sharpen);
    return clamp(sharpened, mn - pad, mx + pad);
}

// Anime contour crispness: darkens ink transitions where local contrast peaks.
vec3 apply_anime_lines(vec2 uv, vec2 ts, vec3 color, float amount, float t, int fg_mode, vec2 flow) {
    float c = luma(color);
    float n = luma(sample_interp_raw(uv + vec2( 0.0, -ts.y), t, fg_mode, flow));
    float s = luma(sample_interp_raw(uv + vec2( 0.0,  ts.y), t, fg_mode, flow));
    float w = luma(sample_interp_raw(uv + vec2(-ts.x,  0.0), t, fg_mode, flow));
    float e = luma(sample_interp_raw(uv + vec2( ts.x,  0.0), t, fg_mode, flow));

    float avg = 0.25 * (n + s + w + e);
    float local_max = max(max(n, s), max(w, e));
    float local_min = min(min(n, s), min(w, e));
    float contrast = local_max - local_min;

    float ink_mask = smoothstep(0.04, 0.24, contrast) * smoothstep(0.0, 0.12, avg - c);
    float darken = 1.0 - ink_mask * clamp(amount, 0.0, 1.0) * 0.42;
    return color * darken;
}

void main() {
    float t = clamp(u_interp_t, 0.0, 1.0);
    vec2 flow = vec2(0.0);
    int eff_fg = 0;
    vec3 base = compute_motion_base(v_uv, u_texel_size, t, u_frame_gen, flow, eff_fg);

    float s = clamp(u_strength, 0.0, 1.5);
    if (s <= 0.001) {
        frag_color = vec4(base, 1.0);
        return;
    }

    vec3 col = base;
    float db = clamp(u_deblock * s, 0.0, 1.0);
    float dn = clamp(u_denoise * s, 0.0, 1.0);
    if (db > 0.001 || dn > 0.001) {
        col = filter_clean(v_uv, u_texel_size, base, db, dn, t, eff_fg, flow);
    }

    float sh = clamp(u_sharpen * s, 0.0, 1.5);
    if (sh > 0.001) {
        col = apply_sharpen(v_uv, u_texel_size, col, sh, t, eff_fg, flow);
    }

    float al = clamp(u_anime_lines * s, 0.0, 1.5);
    if (al > 0.001) {
        col = apply_anime_lines(v_uv, u_texel_size, col, min(al, 1.0), t, eff_fg, flow);
    }

    // Gentle local contrast punch in Cinema / Anime modes so colors pop on OLED black
    float punch = clamp((u_sharpen * 0.08 + u_anime_lines * 0.06) * s, 0.0, 0.16);
    if (punch > 0.001) {
        col = clamp((col - 0.5) * (1.0 + punch) + 0.5, 0.0, 1.0);
    }

    frag_color = vec4(clamp(col, 0.0, 1.0), 1.0);
}
"#;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EnhanceParams {
    pub deblock: f32,
    pub denoise: f32,
    pub sharpen: f32,
    pub anime_lines: f32,
    pub strength: f32,
}

pub fn preset_params(preset: EnhancePreset, strength: f32) -> EnhanceParams {
    let s = strength.clamp(0.0, 1.5);
    match preset {
        EnhancePreset::Off => EnhanceParams {
            deblock: 0.0,
            denoise: 0.0,
            sharpen: 0.0,
            anime_lines: 0.0,
            strength: 0.0,
        },
        EnhancePreset::Clean => EnhanceParams {
            deblock: 0.70,
            denoise: 0.75,
            sharpen: 0.15,
            anime_lines: 0.0,
            strength: s,
        },
        EnhancePreset::Sharp => EnhanceParams {
            deblock: 0.0,
            denoise: 0.0,
            sharpen: 0.90,
            anime_lines: 0.0,
            strength: s,
        },
        EnhancePreset::Cinema => EnhanceParams {
            deblock: 0.55,
            denoise: 0.50,
            sharpen: 0.78,
            anime_lines: 0.18,
            strength: s,
        },
        EnhancePreset::Anime => EnhanceParams {
            deblock: 0.72,
            denoise: 0.65,
            sharpen: 1.05,
            anime_lines: 0.95,
            strength: s,
        },
    }
}

pub fn frame_gen_code(mode: FrameGenMode) -> i32 {
    match mode {
        FrameGenMode::Off => 0,
        FrameGenMode::Smooth => 1,
        FrameGenMode::Flow => 2,
    }
}

pub fn compute_interp_phase(
    curr_time: Option<Instant>,
    frame_interval_sec: f64,
    has_prev: bool,
    is_playing: bool,
    now: Instant,
) -> f32 {
    if !is_playing || !has_prev {
        return 1.0;
    }
    let Some(ct) = curr_time else {
        return 1.0;
    };
    let interval = frame_interval_sec.clamp(1.0 / 120.0, 1.0 / 8.0);
    let elapsed = now.saturating_duration_since(ct).as_secs_f64();
    (elapsed / interval).clamp(0.0, 1.0) as f32
}

struct GlResources {
    program: glow::Program,
    vao: glow::VertexArray,
    tex_curr: glow::Texture,
    tex_prev: glow::Texture,
    tex_w: usize,
    tex_h: usize,
    prev_w: usize,
    prev_h: usize,
    u_tex_curr: Option<glow::UniformLocation>,
    u_tex_prev: Option<glow::UniformLocation>,
    u_texel_size: Option<glow::UniformLocation>,
    u_deblock: Option<glow::UniformLocation>,
    u_denoise: Option<glow::UniformLocation>,
    u_sharpen: Option<glow::UniformLocation>,
    u_anime_lines: Option<glow::UniformLocation>,
    u_strength: Option<glow::UniformLocation>,
    u_frame_gen: Option<glow::UniformLocation>,
    u_interp_t: Option<glow::UniformLocation>,
}

struct PendingFrame {
    frame_id: u64,
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

struct EnhancerShared {
    gl_res: Option<GlResources>,
    failed: bool,
    frame_size: (usize, usize),
    uploaded_frame_id: u64,
    curr_time: Option<Instant>,
    frame_interval_sec: f64,
    has_prev: bool,
    pending_frame: Option<PendingFrame>,
    render_frames_window: u32,
    render_window_start: Instant,
    render_fps: f32,
    last_log_time: Instant,
    last_active_fg: i32,
}

impl Default for EnhancerShared {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            gl_res: None,
            failed: false,
            frame_size: (0, 0),
            uploaded_frame_id: 0,
            curr_time: None,
            frame_interval_sec: 1.0 / 24.0,
            has_prev: false,
            pending_frame: None,
            render_frames_window: 0,
            render_window_start: now,
            render_fps: 0.0,
            last_log_time: now,
            last_active_fg: 0,
        }
    }
}

#[derive(Clone, Default)]
pub struct VideoEnhancer {
    shared: Arc<Mutex<EnhancerShared>>,
}

impl VideoEnhancer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn update_frame(&self, frame_id: u64, width: usize, height: usize, rgba: &[u8]) {
        let expected = width * height * 4;
        if width == 0 || height == 0 || rgba.len() < expected {
            return;
        }
        if let Ok(mut sh) = self.shared.lock() {
            sh.frame_size = (width, height);
            sh.pending_frame = Some(PendingFrame {
                frame_id,
                width,
                height,
                rgba: rgba[..expected].to_vec(),
            });
        }
    }

    pub fn clear(&self) {
        if let Ok(mut sh) = self.shared.lock() {
            sh.frame_size = (0, 0);
            sh.uploaded_frame_id = 0;
            sh.curr_time = None;
            sh.frame_interval_sec = 1.0 / 24.0;
            sh.has_prev = false;
            sh.pending_frame = None;
            sh.render_fps = 0.0;
            sh.render_frames_window = 0;
        }
    }

    pub fn frame_size(&self) -> (usize, usize) {
        self.shared.lock().map(|s| s.frame_size).unwrap_or((0, 0))
    }

    pub fn has_failed(&self) -> bool {
        self.shared.lock().map(|s| s.failed).unwrap_or(true)
    }

    pub fn paint_callback(
        &self,
        rect: egui::Rect,
        preset: EnhancePreset,
        strength: f32,
        frame_gen: FrameGenMode,
        is_playing: bool,
    ) -> egui::PaintCallback {
        let shared = self.shared.clone();
        let params = preset_params(preset, strength);
        egui::PaintCallback {
            rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |_info, painter| {
                let gl = painter.gl();
                let now = Instant::now();
                if let Ok(mut sh) = shared.lock() {
                    if sh.failed {
                        return;
                    }
                    if sh.gl_res.is_none() {
                        match unsafe { init_gl(gl) } {
                            Ok(res) => {
                                let renderer = unsafe { gl.get_parameter_string(glow::RENDERER) };
                                let version = unsafe { gl.get_parameter_string(glow::VERSION) };
                                eprintln!(
                                    "[enhancer] GLSL OK | GPU: {renderer} | OpenGL: {version}"
                                );
                                sh.gl_res = Some(res);
                            }
                            Err(err) => {
                                eprintln!("[enhancer] GLSL init failed: {err}");
                                sh.failed = true;
                                return;
                            }
                        }
                    }

                    // Upload latest queued video frame on the GL thread
                    let pending = sh.pending_frame.take();
                    if let Some(pf) = pending {
                        if pf.frame_id != sh.uploaded_frame_id {
                            let same_res = sh
                                .gl_res
                                .as_ref()
                                .map(|r| r.tex_w == pf.width && r.tex_h == pf.height)
                                .unwrap_or(false);

                            let dt = sh
                                .curr_time
                                .map(|ct| now.saturating_duration_since(ct).as_secs_f64());
                            let continuous = same_res
                                && sh.uploaded_frame_id != 0
                                && matches!(dt, Some(d) if (0.008..=0.25).contains(&d));

                            if continuous {
                                if let Some(d) = dt {
                                    let clamped = d.clamp(1.0 / 120.0, 1.0 / 8.0);
                                    sh.frame_interval_sec =
                                        sh.frame_interval_sec * 0.8 + clamped * 0.2;
                                }
                                if let Some(ref mut res) = sh.gl_res {
                                    std::mem::swap(&mut res.tex_prev, &mut res.tex_curr);
                                    std::mem::swap(&mut res.prev_w, &mut res.tex_w);
                                    std::mem::swap(&mut res.prev_h, &mut res.tex_h);
                                    unsafe {
                                        upload_texture(gl, res, pf.width, pf.height, &pf.rgba);
                                    }
                                }
                                sh.has_prev = true;
                            } else {
                                if let Some(ref mut res) = sh.gl_res {
                                    unsafe {
                                        upload_texture(gl, res, pf.width, pf.height, &pf.rgba);
                                    }
                                }
                                sh.has_prev = false;
                            }

                            sh.curr_time = Some(now);
                            sh.uploaded_frame_id = pf.frame_id;
                        }
                    }

                    let prev_ready = sh.has_prev
                        && sh
                            .gl_res
                            .as_ref()
                            .map(|r| r.prev_w == r.tex_w && r.prev_h == r.tex_h)
                            .unwrap_or(false);
                    let active_fg = if prev_ready && is_playing {
                        frame_gen_code(frame_gen)
                    } else {
                        0
                    };
                    sh.last_active_fg = active_fg;

                    let interp_t = compute_interp_phase(
                        sh.curr_time,
                        sh.frame_interval_sec,
                        prev_ready,
                        is_playing && active_fg != 0,
                        now,
                    );

                    // Track render FPS over 0.5s windows
                    sh.render_frames_window += 1;
                    let win_s = now
                        .saturating_duration_since(sh.render_window_start)
                        .as_secs_f32();
                    if win_s >= 0.5 {
                        sh.render_fps = sh.render_frames_window as f32 / win_s;
                        sh.render_frames_window = 0;
                        sh.render_window_start = now;
                    }

                    if let Some(ref res) = sh.gl_res {
                        if res.tex_w > 0 && res.tex_h > 0 {
                            unsafe {
                                draw_quad(gl, res, params, active_fg, interp_t);
                            }
                            if is_playing
                                && now
                                    .saturating_duration_since(sh.last_log_time)
                                    .as_secs_f32()
                                    >= 3.0
                            {
                                let src_fps = 1.0 / sh.frame_interval_sec.max(0.001);
                                eprintln!(
                                    "[enhancer] {}x{} | preset={:?} str={:.2} | fg={} (req={:?}) t={:.2} | {:.1}->{:.1} FPS",
                                    res.tex_w,
                                    res.tex_h,
                                    preset,
                                    params.strength,
                                    active_fg,
                                    frame_gen,
                                    interp_t,
                                    src_fps,
                                    sh.render_fps
                                );
                                sh.last_log_time = now;
                            }
                        }
                    }
                }
            })),
        }
    }

    pub fn destroy(&self, gl: &glow::Context) {
        if let Ok(mut sh) = self.shared.lock() {
            if let Some(res) = sh.gl_res.take() {
                unsafe {
                    gl.delete_texture(res.tex_curr);
                    gl.delete_texture(res.tex_prev);
                    gl.delete_vertex_array(res.vao);
                    gl.delete_program(res.program);
                }
            }
        }
    }
}

unsafe fn compile_shader(
    gl: &glow::Context,
    shader_type: u32,
    src: &str,
) -> Result<glow::Shader, String> {
    let shader = gl.create_shader(shader_type)?;
    gl.shader_source(shader, src);
    gl.compile_shader(shader);
    if !gl.get_shader_compile_status(shader) {
        let log = gl.get_shader_info_log(shader);
        gl.delete_shader(shader);
        return Err(log);
    }
    Ok(shader)
}

unsafe fn create_video_texture(gl: &glow::Context) -> Result<glow::Texture, String> {
    let tex = gl.create_texture()?;
    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
    gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_WRAP_S,
        glow::CLAMP_TO_EDGE as i32,
    );
    gl.tex_parameter_i32(
        glow::TEXTURE_2D,
        glow::TEXTURE_WRAP_T,
        glow::CLAMP_TO_EDGE as i32,
    );
    gl.bind_texture(glow::TEXTURE_2D, None);
    Ok(tex)
}

unsafe fn init_gl(gl: &glow::Context) -> Result<GlResources, String> {
    let vs = compile_shader(gl, glow::VERTEX_SHADER, VERT_SRC_330)?;
    let fs = match compile_shader(gl, glow::FRAGMENT_SHADER, FRAG_SRC_330) {
        Ok(s) => s,
        Err(e) => {
            gl.delete_shader(vs);
            return Err(format!("fragment: {e}"));
        }
    };

    let program = gl.create_program()?;
    gl.attach_shader(program, vs);
    gl.attach_shader(program, fs);
    gl.link_program(program);
    gl.delete_shader(vs);
    gl.delete_shader(fs);

    if !gl.get_program_link_status(program) {
        let log = gl.get_program_info_log(program);
        gl.delete_program(program);
        return Err(format!("link: {log}"));
    }

    let vao = gl.create_vertex_array()?;
    let tex_curr = create_video_texture(gl)?;
    let tex_prev = create_video_texture(gl)?;

    let u_tex_curr = gl.get_uniform_location(program, "u_tex_curr");
    let u_tex_prev = gl.get_uniform_location(program, "u_tex_prev");
    let u_texel_size = gl.get_uniform_location(program, "u_texel_size");
    let u_deblock = gl.get_uniform_location(program, "u_deblock");
    let u_denoise = gl.get_uniform_location(program, "u_denoise");
    let u_sharpen = gl.get_uniform_location(program, "u_sharpen");
    let u_anime_lines = gl.get_uniform_location(program, "u_anime_lines");
    let u_strength = gl.get_uniform_location(program, "u_strength");
    let u_frame_gen = gl.get_uniform_location(program, "u_frame_gen");
    let u_interp_t = gl.get_uniform_location(program, "u_interp_t");

    Ok(GlResources {
        program,
        vao,
        tex_curr,
        tex_prev,
        tex_w: 0,
        tex_h: 0,
        prev_w: 0,
        prev_h: 0,
        u_tex_curr,
        u_tex_prev,
        u_texel_size,
        u_deblock,
        u_denoise,
        u_sharpen,
        u_anime_lines,
        u_strength,
        u_frame_gen,
        u_interp_t,
    })
}

unsafe fn upload_texture(
    gl: &glow::Context,
    res: &mut GlResources,
    width: usize,
    height: usize,
    rgba: &[u8],
) {
    gl.active_texture(glow::TEXTURE0);
    gl.bind_texture(glow::TEXTURE_2D, Some(res.tex_curr));
    gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);

    if res.tex_w == width && res.tex_h == height {
        gl.tex_sub_image_2d(
            glow::TEXTURE_2D,
            0,
            0,
            0,
            width as i32,
            height as i32,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(Some(rgba)),
        );
    } else {
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA8 as i32,
            width as i32,
            height as i32,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(Some(rgba)),
        );
        res.tex_w = width;
        res.tex_h = height;
    }
    gl.bind_texture(glow::TEXTURE_2D, None);
}

unsafe fn draw_quad(
    gl: &glow::Context,
    res: &GlResources,
    params: EnhanceParams,
    frame_gen: i32,
    interp_t: f32,
) {
    let blend_was_enabled = gl.is_enabled(glow::BLEND);
    gl.disable(glow::BLEND);

    gl.use_program(Some(res.program));
    gl.bind_vertex_array(Some(res.vao));

    gl.active_texture(glow::TEXTURE0);
    gl.bind_texture(glow::TEXTURE_2D, Some(res.tex_curr));
    gl.active_texture(glow::TEXTURE1);
    gl.bind_texture(glow::TEXTURE_2D, Some(res.tex_prev));

    if let Some(ref loc) = res.u_tex_curr {
        gl.uniform_1_i32(Some(loc), 0);
    }
    if let Some(ref loc) = res.u_tex_prev {
        gl.uniform_1_i32(Some(loc), 1);
    }
    if let Some(ref loc) = res.u_texel_size {
        gl.uniform_2_f32(Some(loc), 1.0 / res.tex_w as f32, 1.0 / res.tex_h as f32);
    }
    if let Some(ref loc) = res.u_deblock {
        gl.uniform_1_f32(Some(loc), params.deblock);
    }
    if let Some(ref loc) = res.u_denoise {
        gl.uniform_1_f32(Some(loc), params.denoise);
    }
    if let Some(ref loc) = res.u_sharpen {
        gl.uniform_1_f32(Some(loc), params.sharpen);
    }
    if let Some(ref loc) = res.u_anime_lines {
        gl.uniform_1_f32(Some(loc), params.anime_lines);
    }
    if let Some(ref loc) = res.u_strength {
        gl.uniform_1_f32(Some(loc), params.strength);
    }
    if let Some(ref loc) = res.u_frame_gen {
        gl.uniform_1_i32(Some(loc), frame_gen);
    }
    if let Some(ref loc) = res.u_interp_t {
        gl.uniform_1_f32(Some(loc), interp_t);
    }

    gl.draw_arrays(glow::TRIANGLES, 0, 3);

    gl.active_texture(glow::TEXTURE1);
    gl.bind_texture(glow::TEXTURE_2D, None);
    gl.active_texture(glow::TEXTURE0);
    gl.bind_texture(glow::TEXTURE_2D, None);
    gl.bind_vertex_array(None);
    gl.use_program(None);

    if blend_was_enabled {
        gl.enable(glow::BLEND);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn preset_params_default_cinema_and_bounds() {
        let off = preset_params(EnhancePreset::Off, 1.0);
        assert_eq!(off.strength, 0.0);
        assert_eq!(off.sharpen, 0.0);

        let def = EnhancePreset::default();
        assert_eq!(def, EnhancePreset::Cinema);
        let cinema = preset_params(def, 0.75);
        assert!(cinema.deblock > 0.0);
        assert!(cinema.denoise > 0.0);
        assert!(cinema.sharpen > 0.0);
        assert!(cinema.anime_lines > 0.0);

        let anime = preset_params(EnhancePreset::Anime, 9.0);
        assert_eq!(anime.strength, 1.5);
        assert!(anime.anime_lines > cinema.anime_lines);
        assert!(anime.sharpen > cinema.sharpen);
    }

    #[test]
    fn interp_phase_clamps_and_pauses_cleanly() {
        let start = Instant::now();
        let mid = start + Duration::from_millis(20);
        let late = start + Duration::from_millis(200);
        let interval = 1.0 / 25.0; // 40ms

        assert_eq!(compute_interp_phase(Some(start), interval, false, true, mid), 1.0);
        assert_eq!(compute_interp_phase(Some(start), interval, true, false, mid), 1.0);
        let p_mid = compute_interp_phase(Some(start), interval, true, true, mid);
        assert!((p_mid - 0.5).abs() < 0.05, "expected ~0.5, got {p_mid}");
        assert_eq!(compute_interp_phase(Some(start), interval, true, true, late), 1.0);

        assert_eq!(frame_gen_code(FrameGenMode::Off), 0);
        assert_eq!(frame_gen_code(FrameGenMode::Smooth), 1);
        assert_eq!(frame_gen_code(FrameGenMode::Flow), 2);
    }
}
