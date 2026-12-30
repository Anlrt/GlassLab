// Glass Lab. All distances in this stage are physical pixels, colors linear.
struct Sheet {
    bounds: vec4f,
    material: vec4f, // index control, optical depth, frost sigma, dispersion
    tint: vec4f,
    light: vec4f,    // light direction, specular gain, absorption
    shade: vec4f,    // contact offset, softness, opacity, fusion distance
    spans: vec4u,
    profiles: vec4f, // inner width, outward depth and width, frost transition
    response: vec4f, // edge frost, bleed, adaptation, explicit width weight
    treatment: vec4f, // solid, stronger contrast, light surface, overlay strength (-1 for a fill)
}
struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(flat) index: u32,
    @location(1) @interpolate(flat) frost: f32,
    @location(2) @interpolate(flat) indices: vec3f,
    @location(3) @interpolate(flat) f0: f32,
    @location(4) @interpolate(flat) rim: vec4f,
}
struct FrameData {
    viewport: vec4f,
    tile: vec4f, // output origin in screen pixels and attachment dimensions
    reflection: vec4f, // per-axis tangent shift of the Projected return ray
}
@group(0) @binding(0) var<uniform> frame: FrameData;
@group(0) @binding(1) var<storage, read> sheets: array<Sheet>;
@group(0) @binding(2) var<storage, read> parts: array<Part>;
@group(0) @binding(3) var background: texture_2d<f32>;
@group(0) @binding(4) var diffuse: texture_2d<f32>;
@group(0) @binding(5) var filtering: sampler;

// The opaque copy touches every display pixel. Keep it independent of the
// optical shader's register footprint and of premultiplied-alpha blending.
@vertex
fn fullscreen(@builtin(vertex_index) n: u32) -> @builtin(position) vec4f {
    let uv = vec2f(f32(n & 1u), f32(n >> 1u));
    return vec4f(uv * 4. - 1., 0, 1);
}

@fragment
fn copy_pixel(@builtin(position) p: vec4f) -> @location(0) vec4f {
    return vec4f(textureLoad(background, vec2i(p.xy + frame.tile.xy), 0).rgb, 1.);
}

@vertex
fn placement(@builtin(vertex_index) n: u32, @builtin(instance_index) index: u32) -> Vertex {
    return place_glass(n,index,vec4f(0.));
}

fn place_glass(n: u32, index: u32, rim: vec4f) -> Vertex {
    let uv = vec2f(f32(n & 1u), f32(n >> 1u));
    let layer = sheets[index];
    let bounds = layer.bounds;
    let p = (mix(bounds.xy, bounds.zw, uv) - frame.tile.xy) / frame.tile.zw;
    // Constant across the sheet. Preserve the final k² - sin² expression
    // in the fragment so it can still use the same fused multiply-add.
    let m = layer.material;
    let frost = m.z * mix(0.34,0.64,smoothstep(0.75,3.,m.z/frame.viewport.z));
    let delta = 0.61 * m.x;
    let dispersion = m.w * (1.66 - 0.66*m.w);
    let indices = 1. + delta * (vec3f(1.) + vec3f(-0.42, 0., 0.57)*dispersion);
    let r0 = delta/(2.+delta);
    return Vertex(vec4f(p * vec2f(2,-2) + vec2f(-1,1), 0, 1), index, frost, indices, r0*r0, rim);
}

struct Surface {
    distance: f32,
    normal: vec2f,
    radius: f32,
    neck: f32,
}

fn field(p: vec2f, layer: Sheet) -> Surface {
    return normalized_field(p,layer,0.015);
}

fn normalized_field(p: vec2f, layer: Sheet, gradient_floor: f32) -> Surface {
    let head = parts[layer.spans.x];
    var a = contour(p, head);
    if layer.spans.y == 1u { return Surface(a.x,a.yz,a.w,0.); }
    let influence = max(0.001, layer.shade.w);
    for (var i = 1u; i < layer.spans.y; i++) {
        let b = contour(p, parts[layer.spans.x + i]);
        let weight = clamp(0.5 + (a.x - b.x) * (0.5 / influence), 0., 1.);
        a = mix(a,b,weight);
        a.x -= influence * weight * (1.0 - weight);
    }
    // A soft union is no longer a distance field at the neck. Its gradient
    // almost vanishes just before separation. Restore a one-pixel silhouette
    // and a unit normal on both facing sides without changing the zero set.
    let g = length(a.yz);
    let metric = max(g,gradient_floor);
    return Surface(a.x / metric, a.yz / metric, a.w, 1.-smoothstep(0.12,0.82,g));
}

// Reconstruct a smooth cubic B-spline at one integer mip using four pairs of
// bilinear weights. Fractional levels have different texel centers.
fn softLevel(uv: vec2f, level: u32) -> vec3f {
    // Both pyramid scales round down on odd extents. Avoid a texture query per ray.
    let first = select(1u, 2u, frame.viewport.w < 0.);
    let size = vec2f(max(vec2u(frame.viewport.xy) >> vec2u(level + first), vec2u(1u)));
    let q = uv * size - 0.5;
    let f = fract(q);
    let t = 1. - f;
    let a = t*t*t * (1./6.);
    let b = (4. - f*f*(6. - 3.*f)) * (1./6.);
    let c = (4. - t*t*(6. - 3.*t)) * (1./6.);
    let d = f*f*f * (1./6.);
    let w = a+b;
    let center = floor(q)+0.5;
    let lo = (center - a/w)/size;
    let hi = (center + 1. + d/(c+d))/size;
    let l = f32(level);
    let row0 = mix(textureSampleLevel(diffuse, filtering, vec2f(hi.x,lo.y), l).rgb,
                   textureSampleLevel(diffuse, filtering, lo, l).rgb, w.x);
    let row1 = mix(textureSampleLevel(diffuse, filtering, hi, l).rgb,
                   textureSampleLevel(diffuse, filtering, vec2f(lo.x,hi.y), l).rgb, w.x);
    return mix(row1,row0,w.y);
}

// Specialize clear-only passes so drivers can remove every B-spline tap.
override sharp_only: bool = false;
fn through(uv: vec2f, sigma: f32) -> vec3f {
    if sharp_only || frame.viewport.w > 0.5 || sigma <= 0.02 {
        return textureSampleLevel(background, filtering, uv, 0.).rgb;
    }
    // Work in full-resolution pixels. For quarter size the wide reduction
    // contributes 1.75, each next one adds 1.75 * 16 * 4^(m-1), and the
    // B-spline adds 16 * 4^m / 3. Total variance = (44/3)*4^m - 91/12.
    let quarter = frame.viewport.w < 0.;
    let curve = select(vec2f(3.68, 1.58), vec2f(14.666667, 7.583333), quarter);
    let variance = sigma*sigma;
    let low = variance * select(1., 2.1/(14.666667-7.583333), quarter);
    if low < 2.1 {
        let sharp = textureSampleLevel(background, filtering, uv, 0.).rgb;
        if low < 0.45 {
            return mix(sharp, textureSampleLevel(diffuse, filtering, uv, 0.).rgb, low*0.48);
        }
        let base = textureSampleLevel(diffuse, filtering, uv, 0.).rgb;
        let soft = mix(base, softLevel(uv, 0u), smoothstep(0.45,2.1,low));
        return mix(sharp,soft,low/2.1);
    }
    let lod = clamp(0.5*log2((variance+curve.y)/curve.x), 0., f32(textureNumLevels(diffuse)-1u));
    let l = u32(lod);
    let a = softLevel(uv, l);
    if fract(lod) < 0.001 { return a; }
    return mix(a,softLevel(uv, l+1u),fract(lod));
}

fn bell(v: f32) -> f32 { return exp2(-1.4427 * v * v); }

// Use the original distance field, including fusion and shear, for the
// inside keyline. Coordinates stay in physical pixels at fractional DPI.
fn keyline(distance: f32, width: f32) -> f32 {
    return clamp(0.5 + distance + max(1., width * frame.viewport.z), 0., 1.);
}

fn solid_pixel(layer: Sheet, d: f32, coverage: f32, shadow: f32) -> vec4f {
    let strong = layer.treatment.y != 0.;
    let pale = layer.treatment.z != 0.;
    let over_ink = layer.treatment.w >= 0.;
    let rim = keyline(d, select(1., 1.75, strong));
    let alpha = coverage + shadow * (1.-coverage);
    if over_ink {
        // The labels and selected fill already exist below the marker.
        // Leave the interior untouched, even during a drag across a glyph.
        let line = rim * coverage * layer.treatment.w;
        return vec4f(vec3f(0.36, 0.94, 0.86)*line, line + shadow*(1.-coverage));
    }
    let base = select(vec3f(0.009, 0.027, 0.062), vec3f(0.86, 0.93, 1.), pale);
    // Keep a hint of the accent without exposing the underlying artwork.
    let fill = mix(base, layer.tint.rgb, layer.tint.a * select(0.05, 0.14, pale));
    let border = select(vec3f(0.47, 0.75, 0.88), vec3f(0.002, 0.009, 0.023), pale);
    let weight = select(0.16, 1., pale || strong);
    return vec4f(mix(fill, border, weight*rim)*coverage, alpha);
}

// Compress only the bright end under light ink. A constant dark overlay
// would lose detail on already dark backgrounds. For dark ink lift the
// black point instead. Do not apply either curve to pre-painted labels.
fn contrast_color(layer: Sheet, d: f32, rgb: vec3f) -> vec3f {
    let rim = keyline(d, 1.5);
    if layer.treatment.w >= 0. {
        return mix(rgb, vec3f(0.36, 0.94, 0.86), rim * layer.treatment.w);
    }
    let c = clamp(rgb, vec3f(0.), vec3f(1.));
    if layer.treatment.z != 0. {
        return mix(mix(vec3f(0.56), vec3f(1.), c), vec3f(0.002, 0.009, 0.023), rim);
    }
    let y = dot(c, vec3f(0.2126, 0.7152, 0.0722));
    let excess = max(y-0.04, 0.);
    let scale = min(1., (0.04 + 0.04*excess/(0.04+excess)) / max(y, 0.0001));
    return mix(c * scale, vec3f(0.47, 0.75, 0.88), rim);
}

@fragment
fn optics(v: Vertex) -> @location(0) vec4f {
    let p = v.position.xy + frame.tile.xy;
    let layer = sheets[v.index];
    let f = field(p, layer);
    let pt = frame.viewport.z;
    let n = f.normal;
    let coverage = clamp(0.5 - f.distance / max(1., abs(n.x)+abs(n.y)), 0., 1.);
    var shadow = 0.;
    if coverage < 1. {
        let dist = max(0., f.distance - n.y * layer.shade.x);
        shadow = layer.shade.z * bell(dist / layer.shade.y);
        if coverage == 0. { return vec4f(0.,0.,0.,shadow); }
    }

    if layer.treatment.x != 0. {
        return solid_pixel(layer, f.distance, coverage, shadow);
    }
    let inset = max(0., -f.distance);
    let depth = min(layer.material.y, f.radius * 0.96);
    let power = layer.material.x;
    // A shallow interior lens and a separate steep meniscus. Rays near the
    // silhouette turn back INTO the artwork. Their turning point makes the
    // reversed image at the edge of a transparent switch or button.
    let dome = max(0., 1. - inset/f.radius);
    let lip = max(0.8, min(0.36*f.radius, 0.168*depth));
    let t = inset/lip;
    // Ease into grazing incidence. A vertical tangent at the very last
    // pixel would skip several dozen source texels as the cursor moves.
    let roll = exp(-t*t/(0.56 + 0.44*t)) * smoothstep(0.,0.46,dome);
    let sinI = 0.990*roll;
    let cosI = sqrt(max(0.,1. - sinI*sinI));
    let eta = 1./(1. + 0.61*power);
    let cosT = sqrt(1. - eta*eta*sinI*sinI);
    let tangent = sinI * (cosT - eta*cosI) / (cosT*cosI + eta*sinI*sinI);
    let bend = depth*tangent;
    let interior = min(0.048*f.radius, 0.105*depth)*power*dome;
    let offset = bend + interior;
    let frost = v.frost;
    // Estimate the source footprint of the rapidly reversing image in
    // the outer pixels. Use the existing pyramid rather than extra passes.
    let footprint = min(1.95, 0.56*depth*power/lip) * roll*roll;
    let sigma = max(frost, footprint);
    let axis = n/frame.viewport.xy;
    let uv = p/frame.viewport.xy - axis*offset;
    // Wavelength-dependent displacement belongs to the refracted ray only.
    // Keep fine color separation on an in-focus rim, taper it on wide frost.
    let spread = layer.material.w * (0.265*bend + 0.228*depth*power*sqrt(roll));
    let chroma = axis*spread;
    var light = through(uv,sigma);
    if spread > 0.055 {
        light.r = through(uv+chroma,sigma).r;
        light.b = through(uv-chroma,sigma).b;
    }

    // Sample the environment through the same frost and absorption as the
    // transmitted image. A bright untreated strip would resemble a border.
    let glint = layer.light.z;
    let key = dot(n, vec2f(-0.54,-0.841665));
    let facing = dot(n, layer.light.xy);
    if roll > 0.003 {
        let outside = p/frame.viewport.xy + axis*(0.6*depth*roll);
        let reflected = through(outside, frost);
        let grazing = (1. - cosI);
        let reflectance = (0.14 + 0.48*glint)*(0.18*roll + 0.24*grazing*grazing);
        light = mix(light,reflected,reflectance);
        light *= 1. + power * roll * (0.26 - 0.46 * grazing);
        // The narrow focus takes its hue from the two actual rays. At a neck
        // the adjacent surfaces catch more of one another's transmitted light.
        let concentration = bell((inset-0.48*pt)/max(0.64,0.63*pt));
        let gain = (0.38 + 0.69*f.neck) * power * concentration * roll;
        light += gain * (0.64*light + 0.36*reflected) * (1.-min(light,vec3f(1.)));
    }
    let tint = layer.tint;
    let transmission = 1. - layer.light.w;
    light = mix(light * (transmission*transmission), tint.rgb, tint.a);
    // Two very soft sources. In linear light even a few percent of white is
    // conspicuous on a dark UI. Small controls receive proportionally less.
    let extent = smoothstep(5., 62., f.radius/pt);
    let spot = bell((1.-abs(key))*4.3) * (0.76+0.24*key)
             + 0.20*bell((1.-facing)*4.0);
    let energy = glint * (0.049+0.098*extent);
    let sparkle = bell((inset - 0.64*pt)/max(0.75,0.92*pt));
    let caustic = (0.18 + 0.82*key*key + 1.6*f.neck*sparkle) * roll;
    light += (vec3f(1.)-light) * vec3f(0.88,0.96,1.) *
             (energy*spot*(sparkle + 0.23*roll) + power*0.016*caustic);
    if layer.treatment.y != 0. { light = contrast_color(layer, f.distance, light); }
    return vec4f(light * coverage, coverage + shadow * (1.-coverage));
}
