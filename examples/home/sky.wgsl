// The application paints its own sky once per size or palette change.
struct Sky {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) phase: f32,
}

@vertex fn vs(@builtin(vertex_index) vertex: u32, @builtin(instance_index) palette: u32) -> Sky {
    let uv = vec2f(f32((vertex << 1u) & 2u), f32(vertex & 2u));
    return Sky(vec4f(uv * vec2f(2, -2) + vec2f(-1, 1), 0, 1), uv, f32(palette & 1u));
}

@fragment fn fs(sky: Sky) -> @location(0) vec4f {
    let uv = sky.uv;
    let violet = mix(vec3f(0.13, 0.035, 0.34), vec3f(0.46, 0.05, 0.12), sky.phase);
    let ice = mix(vec3f(0.015, 0.4, 0.54), vec3f(0.43, 0.16, 0.09), sky.phase);
    let u = uv.x + 0.12 * sky.phase;
    let wave = uv.y - 0.43 + 0.21 * sin(4.0 * u + 2.45) + 0.37 * u;
    let bend = wave + 0.06 * sin(7.5 * u - 3.2);
    let edge = exp(-abs(11.0 * bend)) * smoothstep(0.0, 0.24, u);
    let falloff = exp(-9.0 * wave * wave);
    let color = vec3f(0.004, 0.009, 0.038)
        + violet * falloff * (0.25 + 0.75 * uv.x)
        + ice * edge * (0.22 + 0.78 * smoothstep(-0.02, 0.01, bend))
        + vec3f(0.0, 0.065, 0.10) * smoothstep(0.65, 1.0, uv.y);
    return vec4f(color, 1.0);
}
