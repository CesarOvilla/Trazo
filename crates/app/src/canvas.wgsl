struct Uniforms {
    // Píxel de la ventana a coordenadas del lienzo.
    matrix: vec4<f32>,
    offset: vec2<f32>,
    size: vec2<f32>,
    // Escala, píxeles por punto, fase del contorno, 1 si el destino es sRGB.
    params: vec4<f32>,
    surround: vec4<f32>,
    // x: 1 si hay selección; y: nivel de mipmap.
    extra: vec4<f32>,
};
@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var art: texture_2d<f32>;
@group(0) @binding(2) var mask: texture_2d<f32>;
@group(0) @binding(3) var smp: sampler;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

fn to_canvas(p: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(dot(u.matrix.xy, p), dot(u.matrix.zw, p)) + u.offset;
}

fn selected(p: vec2<f32>) -> bool {
    let c = to_canvas(p);
    if any(c < vec2<f32>(0.0)) || any(c >= u.size) { return false; }
    return textureSampleLevel(mask, smp, c / u.size, 0.0).r >= 0.5;
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let scale = u.params.x;
    let ppp = u.params.y;
    let c = to_canvas(pos.xy);

    var uv = c / u.size;
    if scale > 1.0 {
        // Bordes de píxel nítidos, con un solo píxel de pantalla de transición.
        let q = c - 0.5;
        let f = clamp((fract(q) - 0.5) * scale + 0.5, vec2<f32>(0.0), vec2<f32>(1.0));
        uv = (floor(q) + f + 0.5) / u.size;
    }
    // Colores premultiplicados en sRGB, igual que la composición y la exportación.
    let px = textureSampleLevel(art, smp, uv, u.extra.y);
    let cell = floor(c * scale / (9.0 * ppp));
    let checker = select(0.80, 0.93, (i32(cell.x) + i32(cell.y)) % 2 == 0);
    let paper = px.rgb + vec3<f32>(checker) * (1.0 - px.a);

    let edge = min(min(c.x, u.size.x - c.x), min(c.y, u.size.y - c.y)) * scale;
    let shade = 1.0 - 0.16 * exp(-max(-edge, 0.0) / (5.0 * ppp));
    var rgb = mix(u.surround.rgb * shade, paper, clamp(edge + 0.5, 0.0, 1.0));

    if u.extra.x > 0.5 && selected(pos.xy) {
        let r = max(1.0, round(ppp));
        let inner = selected(pos.xy + vec2<f32>(r, 0.0)) && selected(pos.xy - vec2<f32>(r, 0.0))
            && selected(pos.xy + vec2<f32>(0.0, r)) && selected(pos.xy - vec2<f32>(0.0, r));
        if !inner {
            let dash = fract((pos.x + pos.y) / (9.0 * ppp) - u.params.z);
            rgb = vec3<f32>(select(0.05, 1.0, dash < 0.5));
        }
    }
    if u.params.w > 0.5 { rgb = to_linear(rgb); }
    return vec4<f32>(rgb, 1.0);
}

// ---- Mipmaps: cada nivel es el promedio del anterior ----
@group(0) @binding(0) var mip_src: texture_2d<f32>;
@group(0) @binding(1) var mip_smp: sampler;
@fragment
fn fs_mip(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let dst = max(vec2<f32>(1.0), floor(vec2<f32>(textureDimensions(mip_src)) / 2.0));
    return textureSampleLevel(mip_src, mip_smp, pos.xy / dst, 0.0);
}
