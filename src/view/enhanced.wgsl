// Glass Lab 0.3.1. Same SDF and substrate as Classic, with an independent
// fragment entry point. Screen-space optics approximate a rounded interface;
// the glass index and dispersion are art-directed, not calibrated glass data.

// Coverage of a pixel square cut by a locally straight edge. In the corners
// the clipped area is triangular. Keep the distance-field neck correction
// for the degenerate normal right at the instant two surfaces connect.
fn edge_area(d: f32, normal: vec2f) -> f32 {
    let a = max(abs(normal.x), abs(normal.y));
    let b = min(abs(normal.x), abs(normal.y));
    let major = max(a, 0.707107);
    let wedge = max(0., 0.5*(major+b) - abs(d));
    let area = select(wedge*wedge/(2.*major*max(b, 0.0001)),
                      0.5-abs(d)/major, abs(d) <= 0.5*(major-b));
    return select(area, 1.-area, d < 0.);
}

// A short directional filter keeps a thin rail legible at grazing incidence.
// Clear upper planes can use it without allocating a frost pyramid.
fn ray_sample(uv: vec2f, axis: vec2f, sigma: f32) -> vec3f {
    if viewport.w > 0.5 && sigma > 0.16 {
        let span = axis * min(1.45, sigma - 0.16);
        return (textureSampleLevel(background, filtering, uv-span, 0.).rgb
              + textureSampleLevel(background, filtering, uv+span, 0.).rgb) * 0.5;
    }
    return through(uv, sigma);
}

@fragment
fn enhanced(v: Vertex) -> @location(0) vec4f {
    let p = v.position.xy;
    let layer = sheets[v.index];
    let f = field(p, layer);
    let pt = viewport.z;
    let n = f.normal;
    let facing = dot(n, layer.light.xy);
    var coverage = 1.;
    var shadow = 0.;
    if f.distance > -0.71 {
        coverage = edge_area(f.distance, n);
        // Wide penumbra plus a much smaller contact lobe. Both are entirely
        // behind the glass and follow deformation and fusion of the surface.
        let blur = layer.shade.y;
        let gap = max(0., f.distance - layer.shade.x*n.y);
        let ambient = bell(gap/(1.12*blur));
        let contact = bell(max(0., f.distance)/max(0.7, blur*0.28));
        shadow = layer.shade.z * (0.72*ambient + 0.18*contact);
        if coverage <= 0. { return vec4f(0., 0., 0., shadow); }
    }

    // At a partially covered pixel, trace from inside the covered portion.
    // Otherwise an entire half pixel would sample the same grazing tangent.
    let inset = max(0.5*coverage, -f.distance);
    let radius = f.radius;
    let depth = min(layer.material.y, radius * 0.96);
    let power = layer.material.x;
    let dome = max(0., 1.-inset/radius);
    let lip = max(0.85, 0.24*depth + 0.017*min(radius, 2.*depth));
    let t = inset/lip;
    let frost = layer.material.z * mix(0.34,0.64,smoothstep(0.75,3.,layer.material.z/pt));
    let axis = n/viewport.xy;
    let center = p/viewport.xy;
    let interior = min(0.043*radius, 0.105*depth)*power*dome;
    let base = center - axis*interior;
    var light: vec3f;
    var highlight = 0.;
    // Most of a large panel has no measurable rim deflection. Avoid the
    // spectral and reflection work there, including for a neutral material.
    if t >= 4.5 || dome <= 0. || power <= 0. || depth <= 0. {
        light = through(base, frost);
    } else {
        let denom = 0.72 + 0.28*t;
        let roll = exp(-0.94*t*t/denom) * smoothstep(0.,0.49,dome);
        let si = 0.99*roll;
        let ci = sqrt(max(0., 1.-si*si));
        // Snell at three indices. Red travels closest to the incident ray.
        // tan(i-r) = sin(i)*(k-cos(i))/(cos(i)*k+sin(i)^2),
        // with k = index*cos(r). No inverse trig or branch at dispersion=0.
        let delta = 0.61 * power;
        // Make small values legible on a thin bevel without increasing the
        // maximum separation at the far end of the slider.
        let dispersion = layer.material.w * (1.66 - 0.66*layer.material.w);
        let index = 1. + delta * (vec3f(1.) + vec3f(-0.42, 0., 0.57)*dispersion);
        let k = sqrt(index*index - si*si);
        let slope = si*(k-ci)/(ci*k+si*si);
        let bend = depth*slope;
        // Project the size of one pixel through the green ray. Keep the
        // singularity at the apparent fold out of the texture footprint.
        let derivative = si * (0.94*t*(1.44+0.28*t)) / (denom*denom*lip);
        let rate = depth*(1.+slope.g*slope.g)*(1./ci - 1./k.g)*derivative;
        // A pixel straddling the silhouette still contains a nonzero span
        // even at the precise turning point where the local derivative is 0.
        let tip = 0.9*roll*roll*power*smoothstep(0.,2.,depth);
        let sigma = max(frost, clamp((rate-1.6)*0.32, tip, 1.95));
        let uv = base - axis*bend.g;
        light = ray_sample(uv, axis, sigma);
        if bend.b - bend.r > 0.02 {
            let weight = smoothstep(0.02,0.12,bend.b - bend.r);
            light.r = mix(light.r,ray_sample(base - axis*bend.r, axis, sigma).r,weight);
            light.b = mix(light.b,ray_sample(base - axis*bend.b, axis, sigma).b,weight);
        }

        if roll > 0.002 {
            // Schlick reflectance is evaluated only on the meniscus. Mix a
            // real sample from outside the silhouette, filtered like the
            // transmitted ray. A flat field keeps its original colour.
            let r0 = delta/(2.+delta);
            let f0 = r0*r0;
            let g = 1.-ci;
            let g2 = g*g;
            let fresnel = f0 + (1.-f0)*g2*g2*g;
            let reflected = ray_sample(center + axis*(0.66*depth*roll), axis, max(frost, 0.7*roll));
            let bevel = smoothstep(0.,0.18,power) * smoothstep(0.,0.75,depth);
            let weight = roll*fresnel*bevel;
            let contrast = max(light - reflected, vec3f(0.));
            light = mix(light, reflected, weight);
            // Concentrate the transmitted colour at the fold. Use positive
            // local contrast instead of adding a white outline to the rim.
            let lobe = roll*roll*roll;
            let focus = 4.*lobe*(1.-lobe);
            let gain = power*(0.34 + 0.45*f.neck)*focus;
            light += contrast*gain*(vec3f(1.) - light);

            // Two narrow softboxes follow the actual scene light. The broad
            // shoulder stays faint on small controls and on frosted panes.
            let key = bell((1.-facing)*5.5);
            let fill = bell((1.+facing)*4.3);
            let extent = smoothstep(6., 65., radius/pt);
            let stripe = bell((inset - 0.88*pt)/max(0.76, 0.91*pt));
            let energy = layer.light.z * (0.050 + 0.136*extent) * bevel;
            // A broad return from the second light is strongest on the
            // opposite shoulder. Its colour comes from the actual backdrop.
            let return_light = max(reflected - light, vec3f(0.));
            light += return_light * (bevel * 0.14 * (0.28+fill) * focus);
            let shoulder = extent * (0.055 + 0.04*facing*facing);
            highlight = energy*((key + 0.63*fill + shoulder)*stripe + (0.32*key+0.12*fill)*roll)*roll;
        }
    }

    let transmission = 1.-layer.light.w;
    light = mix(light * (transmission*transmission), layer.tint.rgb, layer.tint.a);
    light += (vec3f(1.)-light)*vec3f(0.92,0.97,1.)*highlight;
    return vec4f(light*coverage, coverage + shadow*(1.-coverage));
}
