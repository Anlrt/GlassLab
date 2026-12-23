@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var bilinear: sampler;

struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) level: u32,
}

@vertex
fn vs(@builtin(vertex_index) i: u32, @builtin(instance_index) level: u32) -> Vertex {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return Vertex(vec4f(uv * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0), uv, level);
}

fn sample_pair(left: f32, right: f32, y: f32, weight: f32) -> vec4f {
    let a = textureSampleLevel(image, bilinear, vec2f(left, y), 0.0);
    let b = textureSampleLevel(image, bilinear, vec2f(right, y), 0.0);
    return mix(a, b, weight);
}

@fragment
fn fs(v: Vertex) -> @location(0) vec4f {
    // Sample in the source texel grid. A fixed half-texel phase would
    // alias fine lines on every odd reduction, e.g. 135 rows into 67.
    let size = vec2f(textureDimensions(image, 0));
    let pos = v.uv * size - 0.5;
    let base = floor(pos);
    let phase = pos - base;
    let origin = base + 0.5;
    let span = select(0.0, 1.0, v.level > 0u);

    // Interpolate [1 2 1]/4 between adjacent source centres. Pairing
    // neighbours gives masses (3-2t) and (1+2t) and their centroids.
    let mass = 1.0 + 2.0 * phase;
    let w = mass * 0.25;
    let lo = (origin - span - (1.0 - phase) / (4.0 - mass)) / size;
    let hi = (origin + span + 1.0 + phase / mass) / size;
    let outer = mix(
        sample_pair(lo.x, hi.x, lo.y, w.x),
        sample_pair(lo.x, hi.x, hi.y, w.x),
        w.y
    );
    if v.level == 0u {
        return outer;
    }

    // Coarser levels add a central pair of weight 1/2 per axis.
    // At a 2:1 ratio this is [1 3 4 4 3 1]/16, separable in 9 reads.
    // Its zeros at periods 2 and 4 suppress aliasing before decimation.
    let mid = (origin + 0.5) / size;
    let row = sample_pair(lo.x, hi.x, mid.y, w.x);
    let column = mix(
        textureSampleLevel(image, bilinear, vec2f(mid.x, lo.y), 0.0),
        textureSampleLevel(image, bilinear, vec2f(mid.x, hi.y), 0.0),
        w.y
    );
    return 0.25 * (outer + row + column + textureSampleLevel(image, bilinear, mid, 0.0));
}
