struct U3 {
    view_proj: mat4x4f,
    sky: vec4f,     // rgb = background, w = ambient
    grid: vec4f,    // X, Y, Z, states
    alive: vec4f,
    fade_a: vec4f,
    fade_b: vec4f,
    tint: vec4f,
}
@group(0) @binding(0) var<uniform> u: U3;

// Draw the projected floor over a soft backdrop before the opaque voxels.
struct Stage {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) floor: u32,
}

@vertex
fn vs_stage(@builtin(vertex_index) vi: u32) -> Stage {
    let corners = array<vec2f, 6>(vec2f(0,0), vec2f(1,0), vec2f(0,1),
                                  vec2f(0,1), vec2f(1,0), vec2f(1,1));
    let uv = corners[vi % 6u];
    var out: Stage;
    out.floor = vi / 6u;
    out.uv = uv;
    out.clip = vec4f(uv * 2.0 - 1.0, 1.0, 1.0);
    if out.floor == 1u {
        let xz = uv * u.grid.xz;
        out.clip = u.view_proj * vec4f(xz.x, 0.0, xz.y, 1.0);
    }
    return out;
}

@fragment
fn fs_stage(in: Stage) -> @location(0) vec4f {
    let p = in.uv * 2.0 - 1.0;
    let grid = in.uv * u.grid.xz / 4.0;
    let width = max(fwidth(grid), vec2f(0.001));
    let lines = abs(fract(grid + 0.5) - 0.5) / width;
    let line = 1.0 - smoothstep(0.0, 1.0, min(lines.x, lines.y));
    let glow = max(0.0, 1.0 - 0.55 * p.x * p.x - 0.48 * (p.y + 0.55) * (p.y + 0.55));
    let sky = mix(u.sky.rgb, u.fade_b.rgb, glow * glow * 0.19);
    let ground = mix(u.sky.rgb, u.fade_a.rgb, 0.07 + line * 0.21);
    return vec4f(select(sky, ground, in.floor == 1u), 1.0);
}

struct VSOut {
    @builtin(position) clip: vec4f,
    @location(0) col: vec3f,
    @location(1) uv: vec2f,
}

// One texel per exposed face, packed by faces::collect.
@group(0) @binding(1) var faces: texture_2d<u32>;
@vertex
fn vs_main(@builtin(vertex_index) vertex: u32) -> VSOut {
    let face = vertex / 6u;
    let width = textureDimensions(faces).x;
    let cell = textureLoad(faces, vec2u(face % width, face / width), 0);
    let vi = array<u32,6>(0u,1u,2u,2u,1u,3u)[vertex % 6u];
    let centre = vec3f(cell.xyz) + 0.5;
    let axis = (cell.w >> 1u) & 3u;
    let uv = vec2f(f32(vi & 1u), f32((vi >> 1u) & 1u)) * 2.0 - 1.0;
    let side = select(-1.0, 1.0, (cell.w & 1u) != 0u);
    let local = vec3f(side, uv);
    let corner = select(select(local, local.zxy, axis == 1u), local.yzx, axis == 2u);
    var out: VSOut;
    out.clip = u.view_proj * vec4f(centre + corner * 0.5, 1.0);
    out.uv = uv;

    let t = (f32(cell.w >> 3u) - 2.0) / max(u.grid.w - 3.0, 1.0);
    let fade = mix(u.fade_a.rgb, u.fade_b.rgb, t);
    let base = select(fade, u.alive.rgb, (cell.w >> 3u) == 1u);
    let height = centre.y / u.grid.y;
    let tint = mix(vec3f(1.0), u.tint.rgb, height * 0.78);
    let key = select(vec3f(0.28, 0.03, 0.62), vec3f(0.15, 1.0, 0.68), side > 0.0);
    let lit = mix(u.sky.w, 1.0, key[axis]);
    out.col = base * tint * lit;
    return out;
}

@fragment
fn fs_main(in: VSOut) -> @location(0) vec4f {
    let edge = max(abs(in.uv.x), abs(in.uv.y));
    let bevel = smoothstep(0.73, 1.0, edge);
    return vec4f(in.col * (1.04 - 0.44 * bevel + 0.09 * in.uv.y), 1.0);
}
