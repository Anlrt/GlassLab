// Glass Lab. All distances in this stage are physical pixels, colors linear.
struct Sheet {
    bounds: vec4f,
    material: vec4f, // index control, optical depth, frost sigma, dispersion
    tint: vec4f,
    light: vec4f,    // light direction, specular gain, absorption
    shade: vec4f,    // contact offset, softness, opacity, fusion distance
    spans: vec4u,
}
struct Part {
    rect: vec4f,
    corner: vec4f,
    flow: vec4f, // displacement in pixels, transverse projection in inverse pixels
}
struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(flat) index: u32,
    @location(1) @interpolate(flat) frost: f32,
    @location(2) @interpolate(flat) indices: vec3f,
    @location(3) @interpolate(flat) f0: f32,
}
struct FrameData {
    viewport: vec4f,
    tile: vec4f, // output origin in screen pixels and attachment dimensions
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
    return Vertex(vec4f(p * vec2f(2,-2) + vec2f(-1,1), 0, 1), index, frost, indices, r0*r0);
}

// Undo the stretch, then the signed shear. Use the transpose of the full
// inverse Jacobian for the normal so the meniscus follows the moving rim.
fn contour(p: vec2f, part: Part) -> vec4f {
    let inv = mat2x2f(part.corner.yz, part.corner.zw);
    let unscaled = inv * (p - part.rect.xy);
    let t = dot(unscaled, part.flow.zw);
    let delta = unscaled - part.flow.xy * (t*t - 0.25);
    let r = part.corner.x;
    let corner = abs(delta) - part.rect.zw + r;
    let outer = max(corner, vec2f(0));
    let radial = length(outer);
    let axial = select(vec2f(0,1), vec2f(1,0), corner.x > corner.y);
    let local = select(axial, outer / max(radial, 0.0001), radial > 0.0001);
    let d = radial + min(0., max(corner.x, corner.y)) - r;
    let gradient = local * sign(delta);
    let normal = inv * (gradient - part.flow.zw * (2.*t*dot(gradient, part.flow.xy)));
    let metric = inverseSqrt(max(0.25, dot(normal,normal)));
    return vec4f(d * metric, normal * metric, max(1., r * metric));
}

struct Surface {
    distance: f32,
    normal: vec2f,
    radius: f32,
    neck: f32,
}

fn field(p: vec2f, layer: Sheet) -> Surface {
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
    let metric = max(g, 0.015);
    return Surface(a.x / metric, a.yz / metric, a.w, 1.-smoothstep(0.12,0.82,g));
}

// Reconstruct a smooth cubic B-spline at one integer mip using four pairs of
// bilinear weights. Fractional levels have different texel centers.
fn softLevel(uv: vec2f, level: u32) -> vec3f {
    // Frost mip zero starts at half resolution. Integer shifts give the
    // same floor on odd extents without re-querying the texture per ray.
    let size = vec2f(max(vec2u(frame.viewport.xy) >> vec2u(level + 1u), vec2u(1u)));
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

fn through(uv: vec2f, sigma: f32) -> vec3f {
    if frame.viewport.w > 0.5 || sigma <= 0.02 {
        return textureSampleLevel(background, filtering, uv, 0.).rgb;
    }
    // The first level is half-size. Account for both the downsample footprint
    // and the reconstruction filter in physical pixels.
    let variance = sigma*sigma;
    if variance < 2.1 {
        let sharp = textureSampleLevel(background, filtering, uv, 0.).rgb;
        if variance < 0.45 {
            return mix(sharp, textureSampleLevel(diffuse, filtering, uv, 0.).rgb, variance*0.48);
        }
        let base = textureSampleLevel(diffuse, filtering, uv, 0.).rgb;
        let soft = mix(base, softLevel(uv, 0u), smoothstep(0.45,2.1,variance));
        return mix(sharp,soft,variance/2.1);
    }
    let lod = clamp(0.5*log2((variance+1.58)/3.68), 0., f32(textureNumLevels(diffuse)-1u));
    let l = u32(lod);
    let a = softLevel(uv, l);
    if fract(lod) < 0.001 { return a; }
    return mix(a,softLevel(uv, l+1u),fract(lod));
}

fn bell(v: f32) -> f32 { return exp2(-1.4427 * v * v); }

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
    return vec4f(light * coverage, coverage + shadow * (1.-coverage));
}
