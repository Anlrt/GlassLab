// Sunset in the high country. All distances are in viewport heights.
// The lake folds the same silhouette back on itself, with wave displacement
// applied before evaluating the ridges. No extra pass or reflection texture.
fn ridge_hash(p: vec4f) -> vec4f {
    var a = fract(p * 0.1031);
    a *= a + 33.33;
    return fract(a * (a + a));
}

fn ridge_cloud(p: vec2f) -> f32 {
    // Adjacent cells must evaluate a shared corner identically, even when
    // the backend contracts multiply/adds in just one lane.
    let v = vec2i(floor(p));
    var u32s = bitcast<vec4u>(vec4i(v.x + 521 * v.y) + vec4i(0, 1, 521, 522));
    u32s *= 0x9e3779b9u;
    u32s = (u32s ^ (u32s >> vec4u(16u))) * 0x7feb352du;
    let n = vec4f(u32s >> vec4u(8u)) * (1. / 16777216.);
    let u = smoothstep(vec2f(0.), vec2f(1.), fract(p));
    let row = mix(n.xy, n.zw, u.y);
    return mix(row.x, row.y, u.x);
}

// Piecewise-linear octaves keep the peaks angular at all resolutions.
fn ridge_rock(x: f32) -> f32 {
    let u = x * vec4f(12., 39., 114., 326.) + vec4f(1., 37., 119., 17.);
    let h = mix(ridge_hash(floor(u)), ridge_hash(floor(u) + 1.), fract(u));
    return dot(h - 0.5, vec4f(0.077, 0.033, 0.014, 0.005));
}

// Taper the silhouette of each crown, with a different height per tree.
fn ridge_pines(x: f32, y: f32, size: f32) -> f32 {
    let row = x * 3.6 / size;
    let id = row + 0.36 * sin(1.09 * row);
    let seed = ridge_hash(floor(id) + vec4f(0., 10., 23., 58.));
    let h = 0.45 + 0.55 * seed.x;
    let t = -y / (size * h);
    let bough = fract((5. + 2.5 * seed.z) * t + seed.y);
    let width = (1. - t) * (0.44 + 0.33 * bough + 0.18 * seed.z);
    let gap = abs(fract(id) - 0.50 + 0.15 * (seed.w - 0.5)) - width;
    return 1. - smoothstep(-0.00063, 0.00063, min(t, gap) * size / 3.6);
}

fn ridgeline(uv: vec2f, aspect: f32) -> vec3f {
    let sx = (uv.x - 0.308) * aspect;
    let shore = 0.656;
    let depth = max(0., uv.y - shore);
    let dist = smoothstep(0., 0.36, depth);
    var x = sx;
    var y = uv.y;
    var wave = 0.;
    if depth > 0. {
        let q = vec2f(sx * 29., 124. * sqrt(depth + 0.02));
        wave = ridge_cloud(q) - 0.5 + 0.54 * (ridge_cloud(q * vec2f(2.4, 3.8)) - 0.5);
        x += wave * (0.012 + depth * 0.34);
        y = shore - depth + wave * (0.007 + depth * 0.20);
    }

    let sun = vec2f(x, y - 0.345);
    let radial = length(sun);
    let glow = exp(-2.8 * radial);
    let gold = vec3f(1., 0.64, 0.34);
    let zenith = mix(vec3f(0.18, 0.24, 0.48), vec3f(0.73, 0.54, 0.69), smoothstep(-0.10, 0.32, y));
    var c = mix(zenith, vec3f(1., 0.71, 0.55), smoothstep(0.20, 0.55, y));
    c += glow * vec3f(0.42, 0.22, 0.04);
    if y < 0.51 {
        let sky = vec2f(x * 4.6, 28. * (y + 0.046 * x + 0.014 * sin(7. * x + 10. * y)));
        let wisp = ridge_cloud(sky * vec2f(3.2, 1.4));
        let cirrus = ridge_cloud(sky + vec2f(0., wisp * 0.55)) + 0.43 * wisp + 0.17 * ridge_cloud(5.1 * sky);
        let veil = (1. - smoothstep(0.31, 0.49, y)) * smoothstep(0.80, 1.44, cirrus);
        c = mix(c, vec3f(1., 0.80, 0.66), 0.27 * veil);
        c += gold * (0.27 * exp(-12. * radial));
        c = mix(c, vec3f(1., 0.985, 0.82), select(1. - smoothstep(0.046, 0.0475, radial), 0., depth > 0.));
    }

    // Backlit stone faces, with warm creases turning blue towards the valley.
    let reach = min(1., abs(x));
    let west = 0.295 + 0.69 * abs(x + 0.32);
    let east = min(0.295 + 0.59 * abs(x - 0.378), 0.227 + 0.47 * abs(x - 0.882));
    let summit = min(0.481, min(west, east)) + ridge_rock(x);
    let haze = exp(-2.65 * reach);
    let sunlit = vec3f(0.56, 0.20, 0.02) * haze;
    // Keep the sun-facing slopes continuous through the centre of the valley.
    let slope = x * inverseSqrt(0.004 + x * x);
    let crease = ridge_rock(x + slope * 0.64 * (y - 0.31) + 2.8 + 0.21 * ridge_rock(y + 0.43 * x));
    var face = vec3f(0.41, 0.39, 0.59) + sunlit;
    face += vec3f(0.125, 0.105, 0.075) * smoothstep(-0.014, 0.025, crease) * exp(-12. * max(0., y - summit));
    face += vec3f(0.31, 0.19, 0.08) * smoothstep(0.37, 0.57, y);
    c = mix(c, face, smoothstep(-0.0008, 0.0008, y - summit));

    let mid = 0.579 - 0.30 * min(0.68, abs(x + 0.084)) + 0.036 * sin(x * 12.8) + ridge_rock(x + 3.2);
    let fog = smoothstep(0.43, 0.68, y);
    let slopes = vec3f(0.22, 0.27, 0.45) + 0.70 * sunlit + vec3f(0.39, 0.28, 0.16) * fog
        + vec3f(0.042, 0.031, 0.020) * smoothstep(-0.027, 0.04, crease);
    c = mix(c, slopes, smoothstep(-0.0008, 0.0008, y - mid));

    let near = 0.656 - 0.31 * min(0.80, abs(x - 0.076)) + 0.017 * sin(x * 19.) + 0.59 * ridge_rock(x + 8.);
    let trees = vec3f(0.064, 0.166, 0.267) + 0.40 * sunlit + vec3f(0.15, 0.113, 0.125) * fog;
    c = mix(c, trees, ridge_pines(x, y - near, 0.008));

    if depth > 0. {
        let light = exp(-abs(x) / (0.068 + dist * 0.085));
        let path = smoothstep(0.56, 0.91, light + wave);
        c = mix(c, vec3f(0.13, 0.235, 0.34), 0.20 + 0.29 * dist);
        c += 0.117 * wave + (path * 0.75 + 0.19 * light) * gold;
    }

    // Two asymmetric, overlapping islands break the mirrored shoreline.
    let land = 0.78 - min(0.26, 0.475 * abs(sx + 0.045)) + 0.37 * ridge_rock(sx + 5.2);
    let coast = 0.702 - 0.028 * sin(sx * 5.) + 0.003 * wave;
    let mirror = max(0., uv.y - coast);
    let island = ridge_pines(sx, uv.y - land - 2. * mirror + mirror * wave, 0.031);
    let pine = vec3f(0.035, 0.113, 0.18) + vec3f(0.18, 0.073, 0.055) * haze;
    c = mix(c, pine, island * (1. - 0.89 * smoothstep(0., 0.033, mirror)));
    let bank = 1.124 - min(0.365, select(0.66, 0.34, sx > 0.) * abs(sx - 0.055)) + 0.78 * ridge_rock(sx + 13.);
    let forest = ridge_pines(sx + 2., uv.y - bank, 0.094);
    let moss = ridge_cloud(uv * vec2f(170. * aspect, 55.));
    let canopy = vec3f(0.025, 0.103, 0.148) + moss * vec3f(0.015, 0.032, 0.043);
    c = mix(c, canopy, forest);
    let edge = bank + 0.102 + 0.035 * sin(21. * sx);
    c = mix(c, canopy * 0.56, ridge_pines(sx + 1.46, uv.y - edge, 0.127));
    let grain = ridge_hash(vec4f(dot(uv, vec2f(823.71, 493.17)))).x;
    return clamp(c + 0.009 * (grain - 0.5), vec3f(0.), vec3f(1.));
}
