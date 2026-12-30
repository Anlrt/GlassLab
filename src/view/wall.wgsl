// Glass Lab · static, opaque background in display sRGB. UV origin is top left.
// Each fold has its own satin sheen, fine fibres, inner caustic and penumbra.
// The curves share a warped coordinate system to keep their trajectories coherent.

fn wall_gauss(t: f32) -> f32 {
    return exp(-t * t);
}

// Wide, translucent surf. In display space so that the pearl remains
// coloured where several folds meet. Cached by Studio just like satin.
fn lagoon(uv: vec2f, aspect: f32) -> vec3f {
    let x = (uv.x - 0.5) * clamp(aspect, 0.85, 2.45);
    let y = uv.y;
    let sky = mix(vec3f(0.39,0.70,0.94),vec3f(0.92,0.90,0.94),
                  smoothstep(-0.2,0.65,y-0.09*x));
    let bow = 0.326 - 0.33*x + 0.32*x*x - 0.045*x*x*x;
    let d = y-bow;
    let aqua = vec3f(0.35,0.88,0.93);
    let gold = vec3f(1.,0.94,0.77);
    let ultramarine = vec3f(0.012,0.16,0.73);
    let blue = vec3f(0.035,0.54,0.90);
    var c = mix(sky, mix(blue, aqua, 0.34+0.29*cos(5.2*x)),
                smoothstep(-0.002,0.007,d));
    c += 0.42*wall_gauss((d-0.004)/0.003)*mix(aqua,gold,smoothstep(-0.7,0.12,x));
    c = mix(c, gold, (0.32+0.25*cos(6.*x))*wall_gauss((d-0.055)/(0.032+0.02*(x+1.))));
    let q = d - 0.13 - 0.054*cos(3.9*x+0.4);
    c = mix(c, vec3f(0.08,0.32,0.71),0.58*wall_gauss(q/0.066)*smoothstep(0.,0.08,d));
    c = mix(c, mix(aqua, gold, 0.32+0.23*sin(5.*x)),0.9*wall_gauss((q-0.094)/0.075));
    let s = y - 0.56 - 0.11*sin(3.35*x+0.57) + 0.26*x;
    c = mix(c, mix(ultramarine,blue,0.36+0.34*cos(3.6*x)),smoothstep(-0.032,0.11,s));
    c += aqua*0.19*wall_gauss((s-0.01)/0.022);
    let v = y - 0.79 + 0.18*sin(3.8*x-0.4) + 0.07*x;
    c = mix(c, vec3f(0.014,0.13,0.52),0.82*wall_gauss((v+0.046)/0.138));
    c = mix(c,blue,0.78*smoothstep(-0.03,0.17,v));
    c += vec3f(0.11,0.37,0.48)*wall_gauss((v-0.138)/0.115);
    let arc = y+0.65*(x-0.66)-0.84;
    c = mix(c,sky,0.96*smoothstep(-0.035,0.063,arc));
    c += mix(aqua, gold, 0.28)*0.26*wall_gauss(arc/0.009);
    c += vec3f(0.09,0.15,0.27)*wall_gauss((s-0.07-0.02*sin(6.*x))/0.015);
    return clamp(c+0.012*wall_fibre_noise(uv),vec3f(0.),vec3f(1.));
}

// Two bands of light continue through floating navigation at the top and
// the controls on the left. Studio caches the background until a resize.
fn polar(uv: vec2f, aspect: f32) -> vec3f {
    let x = (uv.x-0.5)*clamp(aspect,1.,2.4);
    let y = uv.y;
    let blue = vec3f(0.085,0.31,0.92);
    let ice = vec3f(0.14,0.98,0.91);
    let iris = vec3f(0.57,0.32,0.96);
    let pearl = vec3f(0.74,0.99,1.);
    let night = vec3f(0.022,0.042,0.117);
    let left = 1.-smoothstep(-0.54,-0.15,x);
    let d = y - 0.13 + 0.112*cos(5.1*x+1.15) - 0.06*sin(7.*x) + left*0.19;
    let q = y - 0.515 + 0.145*sin(3.9*x+0.58) + left*0.145;
    var c = night + blue*(0.39*wall_gauss(d/0.18)+0.4*wall_gauss(q/0.13));
    c += ice*0.28*wall_gauss((x-0.4)/0.42)*wall_gauss((y-0.26)/0.24);
    c += iris*0.23*wall_gauss((x+0.58)/0.48)*wall_gauss((y-0.5)/0.34);
    c = wall_fold(c,x,d+0.13,0.32,iris,blue,night,pearl,0.98,1.3,0.85);
    c = wall_fold(c,x,d,0.27,blue,ice,night,pearl,0.88,0.4,0.86);
    c = wall_fold(c,x,q+0.08,0.48,blue,iris,night,pearl,0.82,1.7,0.95);
    c = wall_fold(c,x,q,0.46,blue,ice,night,pearl,1.14,2.,0.93);
    let quiet = left * (0.65 * wall_gauss((y-0.31)/0.12) + 0.59*wall_gauss((y-0.07)/0.08))
                + smoothstep(0.22,0.5,abs(x))*0.54*wall_gauss((y-0.59)/0.06);
    let fade = (1.-0.74*smoothstep(0.58,0.96,y)) * (1.-quiet);
    return clamp(c*fade + vec3f(0.012*wall_fibre_noise(uv)), vec3f(0.), vec3f(1.));
}

fn wall_fibre_noise(uv: vec2f) -> f32 {
    let a = fract(vec3f(uv.x, uv.y, uv.x) * vec3f(239.71, 173.43, 199.17));
    let b = a + vec3f(dot(a, a.yzx + vec3f(19.19)));
    return fract((b.x + b.y) * b.z) - 0.5;
}

fn wall_fold(
    behind: vec3f, x: f32, d: f32, width: f32,
    tone_a: vec3f, tone_b: vec3f, ink: vec3f, glint: vec3f,
    gain: f32, phase: f32, opacity: f32
) -> vec3f {
    let t = d / width;
    let p = max(t, 0.0);
    let light = sin(7.0 * x + phase) * 0.5 + 0.5;
    let hue = mix(tone_a, tone_b, 0.48 + 0.4 * cos(2.8 * x + 3.0 * t + phase));
    let glow = mix(hue, glint, 0.21 + 0.26 * wall_gauss((x + 0.08) / 0.19));
    let shadowed = behind * (1.0 - 0.34 * wall_gauss((d + 0.034) / 0.086))
        + glow * (0.135 * gain * wall_gauss(d / 0.032));

    let strands = sin((p + 0.06 * cos(2.0 * x + phase)) * 75.0 + phase) * 0.5 + 0.5;
    let silk = sin((t * t * 0.6 + t) * 340.0 + phase) * 0.5 + 0.5;
    let satin = 0.09 + 0.18 * wall_gauss((p - 0.5) / 0.37)
        + (0.31 + 0.36 * light) * exp(-9.0 * p)
        + (0.19 + 0.26 * light) * wall_gauss((p - 0.24 - 0.13 * cos(4.0 * x + phase)) / 0.15)
        + (strands * 0.043 + silk * 0.038) * wall_gauss((t - 0.3) / 0.28) * (0.45 + 0.55 * light)
        + 0.14 * wall_gauss((t - 0.085 - 0.075 * sin(6.0 * x + phase)) / 0.025) * light;

    let body = ink * 0.87 + hue * (gain * satin)
        + tone_b * (0.25 * gain * wall_gauss((t - 0.43) / 0.105) * light)
        + glow * (gain * (0.4 + 0.42 * light) * exp(-38.0 * p));
    let coverage = smoothstep(-0.0015, 0.0015, d) * opacity * (1.0 - smoothstep(0.32, 1.18, p));
    let rim = (0.24 + 0.32 * light) * wall_gauss(d / 0.0022)
        + 0.186 * wall_gauss((p - 0.046 - 0.03 * sin(5.0 * x + phase)) / 0.005) * coverage;
    return mix(shadowed, body, coverage) + glow * (gain * rim);
}

fn wallpaper(uv: vec2f, aspect: f32, style: u32) -> vec3f {
    let warm = style == 1u;
    let ink = select(vec3f(0.015, 0.035, 0.114), vec3f(0.12, 0.025, 0.096), warm);
    let bright = select(vec3f(0.032, 0.88, 0.93), vec3f(1.0, 0.52, 0.18), warm);
    let mid = select(vec3f(0.105, 0.343, 0.98), vec3f(0.97, 0.115, 0.23), warm);
    let lilac = select(vec3f(0.721, 0.51, 1.0), vec3f(0.795, 0.256, 0.96), warm);
    let glint = select(vec3f(0.72, 0.99, 1.0), vec3f(1.0, 0.84, 0.52), warm);

    // Keep the crest beneath the default lens as the window aspect changes.
    let anchor = (uv.x - 0.375) * clamp(aspect, 0.97, 2.44);
    let x = anchor - 0.181 * sin(6.6 * (uv.y - 0.494) + 0.2 * anchor) + 0.12 * (uv.y - 0.5)
        + select(0.0, 0.38 * sin(4.0 * (uv.y - 0.48)), warm);
    let y = uv.y + select(0.0, 0.07 * sin(5.0 * anchor), warm);

    var c = ink * (1.0 + 0.35 * cos(2.0 * x + 3.0 * y));
    c += lilac * (0.33 * wall_gauss((x + 0.08) / 0.61) * wall_gauss((y - 0.24) / 0.28));
    c += mid * (0.36 * wall_gauss((x + 0.30) / 0.65) * wall_gauss((y - 0.37) / 0.50));
    c += bright * (0.52 * wall_gauss((x - 0.48) / 0.58) * wall_gauss((y - 0.32) / 0.37));
    c = wall_fold(c, x, y - 0.36 + 0.12 * cos(4.5 * x + 1.3), 0.57,
        lilac, mid, ink, glint, 0.86, 1.6, 0.94);
    c = wall_fold(c, x, y - 0.445 + 0.238 * cos(3.4 * x + 1.19), 0.39,
        mid, lilac, ink, glint, 0.84, 0.83, 0.88);
    c = wall_fold(c, x, y - 0.395 + 0.226 * sin(2.85 * x + 0.02), 0.38,
        lilac, mid, ink, glint, 1.08, -1.23, 0.94);
    c = wall_fold(c, x, y - 0.488 + 0.248 * sin(3.2 * x) + 0.012 * sin(7.1 * x), 0.50,
        bright, mid, ink, glint, 1.12, 2.16, 0.95);
    c = wall_fold(c, x, y - 0.709 + 0.298 * sin(3.02 * x + 0.48), 0.34,
        mid, bright, ink, glint, 0.96, -1.14, 0.96);
    c = wall_fold(c, x, y - 0.85 + 0.234 * sin(3.5 * x + 0.35), 0.44,
        mid, lilac, ink, glint, 1.24, 2.16, 0.96);

    let falloff = 0.22 + 0.78 * smoothstep(0.0, 0.32, uv.y) * (1.0 - smoothstep(0.67, 1.0, uv.y));
    return clamp(c * falloff + vec3f(0.012 * wall_fibre_noise(uv)), vec3f(0.0), vec3f(1.0));
}
