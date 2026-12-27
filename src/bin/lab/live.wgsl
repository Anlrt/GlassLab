// Linear-light fields. The sRGB attachment performs the transfer on output.
struct Motion {
    screen: vec4f, // inverse size, aspect, phase
    wave: vec4f,   // sin(t), cos(t), sin(2t), cos(2t)
    sky: vec4f,
    depth: vec4f,
    far_silk: vec4f,
    crest_silk: vec4f,
    near_silk: vec4f,
    ice: vec4f,
    crest_shade: vec4f,
    near_shade: vec4f,
    pearl: vec4f,
}
@group(0) @binding(0) var<uniform> motion: Motion;

@vertex
fn vs(@builtin(vertex_index) n: u32) -> @builtin(position) vec4f {
    return vec4f(vec2f(f32((n << 1u) & 2u), f32(n & 2u)) * 2. - 1., 0., 1.);
}

fn lobe(x: f32) -> f32 {
    return 1. / (1. + x*x);
}

// Each fold uses its own moving crest and an interior ridge that can drift
// across the fabric. The narrow glints give refracted rays a precise landmark.
fn fold(behind: vec3f, q: f32, along: f32, deep: vec3f, silk: vec3f, pearl: vec3f) -> vec3f {
    let footprint = max(fwidth(q), 0.0005);
    let facing = 0.5 + 0.5 * sin(along + 2.8*q);
    let gloss = facing * facing;
    let ridge = 0.37 - 0.27 * facing;
    let shoulder = lobe((q - ridge) * 8.5);
    let fibres = sin(153.*q + along) * (1. - smoothstep(0.008, 0.023, footprint));
    let grain = 1. + 0.047 * fibres;
    let sheen = (0.035 + 0.67*gloss) * shoulder + (0.16 + 0.38*facing) * lobe(q * 22.);
    let body = deep * (0.23 + 0.77*shoulder) + silk * (grain * sheen);
    let edge = lobe(q / (0.003 + 0.59*footprint));
    let thread = lobe((q - 0.47 * ridge) / (0.0045 + 0.55*footprint));
    let lit = body + pearl * ((0.09 + 0.53*gloss) * edge + 0.21*gloss * thread);
    let mask = smoothstep(-footprint, footprint, q) * (1. - smoothstep(0.43, 1.15, q));
    let shadowed = behind * (1. - 0.66 * lobe((q + 0.08) * 7.));
    let bloom = silk * (0.072 * gloss * lobe(q * 4.5));
    return mix(shadowed, lit, mask) + bloom;
}

@fragment
fn fs(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let uv = pos.xy * motion.screen.xy;
    let t = motion.screen.w;
    let w = motion.wave;
    // Warp the shared domain first so all three ridges drift together.
    let ax = (uv.x - 0.5) * motion.screen.z;
    let y = uv.y + 0.033*w.z;
    let x = ax - 0.115*sin(5.9*y + 0.8*ax + 0.72*w.x) + 0.073*w.y;
    let a = sin(3.55*x + 0.40*w.z);
    let b = cos(4.62*x + 0.88*w.x);
    let c = sin(6.65*x - 0.55*w.w);

    let mist = vec2f(1.7*ax - 0.38*w.x, 3.2*y - 1.1 + 0.4*w.y);
    var color = motion.sky.rgb + mix(motion.depth.rgb, motion.far_silk.rgb, uv.x)
                * (0.30 / (1. + dot(mist, mist)));
    let rim = mix(motion.far_silk.rgb, motion.near_silk.rgb, smoothstep(-0.2, 0.9, x));
    let far = 0.29 + 0.117*b + 0.10*x + 0.072*w.x;
    color = fold(color, (y - far) / (0.32 - 0.09*a), 5.3*x - 2.*t - 1.3,
                 motion.depth.rgb, rim, motion.pearl.rgb);
    let sheen = mix(motion.crest_silk.rgb, motion.crest_shade.rgb, 0.49 - 0.48*a);
    let crest = 0.48 - 0.155*x - 0.202*a + 0.035*c;
    color = fold(color, (y - crest) / (0.47 + 0.13*b), 4.3*x + 2.*t + 0.9,
                 motion.depth.rgb, sheen, motion.ice.rgb);
    let fringe = mix(motion.far_silk.rgb, motion.near_silk.rgb, 0.52 + 0.41*c);
    let near = 0.785 - 0.20*x - 0.168*b + 0.059*c - 0.049*w.x;
    color = fold(color, (y - near) / (0.34 - 0.11*a), 6.1*x - 3.*t + 2.35,
                 motion.near_shade.rgb, fringe, motion.pearl.rgb);

    // A soft vignette leaves space for UI. Screen-locked dither avoids
    // crawling noise during playback and banding in the darker gradients.
    let edge = smoothstep(0., 0.41, uv.y) * (1. - smoothstep(0.66, 1.02, uv.y));
    let noise = fract(52.982 * fract(dot(pos.xy, vec2f(0.06711, 0.005838)))) - 0.5;
    let light = color * (0.32 + 0.68*edge);
    return vec4f(light + 0.0065*noise*sqrt(light), 1.);
}
