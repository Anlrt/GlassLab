// Glass Lab. Same SDF and substrate as Classic, with an independent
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
    if (sharp_only || frame.viewport.w > 0.5) && sigma > 0.16 {
        let span = axis * min(1.45, sigma - 0.16);
        return (textureSampleLevel(background, filtering, uv-span, 0.).rgb
              + textureSampleLevel(background, filtering, uv+span, 0.).rgb) * 0.5;
    }
    return through(uv, sigma);
}

// Tone is f32 by default and f16 only on explicitly enabled devices. Avoid
// hard light/dark switches on moving artwork. A rational shoulder compresses
// bright regions; dark ink uses the complementary response.
alias Spectrum = vec3<Tone>;
fn finish_color(rgb: vec3f, tint: vec4f, dim: f32, adapt: f32, shine: f32) -> vec3f {
    var c = Spectrum(rgb);
    if adapt != 0. {
        let y = clamp(dot(c, Spectrum(0.2126, 0.7152, 0.0722)), 0., 1.);
        if adapt > 0. {
            c *= 1./(1.+Tone(adapt)*5.5*y);
        } else {
            c = mix(c, Spectrum(1.), -Tone(adapt)*0.46*(1.-y));
        }
    }
    let transmission = 1.-Tone(dim);
    c = mix(c * (transmission*transmission), Spectrum(tint.rgb), Tone(tint.a));
    c += (Spectrum(1.)-c)*Spectrum(0.92,0.97,1.)*Tone(shine);
    return vec3f(c);
}

// Both models use the same per-channel footprint. The profile supplies
// -d(log(sin(i)))/d(inset) so a different lip shape keeps its own filter.
fn spectral_ray(base: vec2f, axis: vec2f, indices: vec3f, depth: f32, power: f32,
                frost: f32, roll: f32, si: f32, ci: f32, derivative_scale: f32,
                outer_rate: f32) -> vec3f {
    // Snell at three indices. Red travels closest to the incident ray.
    // tan(i-r) = sin(i)*(k-cos(i))/(cos(i)*k+sin(i)^2),
    // with k = index*cos(r). No inverse trig or branch at dispersion=0.
    let k = sqrt(indices*indices - si*si);
    let slope = si*(k-ci)/(ci*k+si*si);
    let bend = depth*slope;
    // A dispersed ray has its own footprint, especially on a small
    // switch. A sufficiently wide frost already covers all three.
    var sigma = vec3f(frost);
    if frost < 1.95 {
        // Differentiate tan(i-r) with respect to sin(i) for each index.
        // Along the inward normal the source coordinate is inset + bend.
        // Its reversed image therefore spans rate - 1 texels per pixel.
        let derivative = si * derivative_scale;
        let rate = depth*derivative*(vec3f(1.) + slope*slope)
                 * (vec3f(1./ci) - vec3f(1.)/k);
        // A box of width w has sigma w/sqrt(12). Keep a narrow floor
        // for pixels straddling the turning point of the silhouette.
        let tip = 0.9*roll*roll*power*smoothstep(0.,2.,depth);
        let net = rate - vec3f(outer_rate);
        sigma = clamp(max(net - vec3f(1.), -net)*0.28867513, vec3f(max(frost,tip)), vec3f(1.95));
    }
    let uv = base - axis*bend.g;
    var light = ray_sample(uv, axis, sigma.g);
    if bend.b - bend.r > 0.02 {
        let weight = smoothstep(0.02,0.12,bend.b - bend.r);
        light.r = mix(light.r,ray_sample(base - axis*bend.r, axis, sigma.r).r,weight);
        light.b = mix(light.b,ray_sample(base - axis*bend.b, axis, sigma.b).b,weight);
    }
    return light;
}

@fragment
fn enhanced(v: Vertex) -> @location(0) vec4f {
    let p = v.position.xy + frame.tile.xy;
    let layer = sheets[v.index];
    let f = field(p, layer);
    let pt = frame.viewport.z;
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

    if layer.treatment.x != 0. {
        return solid_pixel(layer, f.distance, coverage, shadow);
    }
    // At a partially covered pixel, trace from inside the covered portion.
    // Otherwise an entire half pixel would sample the same grazing tangent.
    let inset = max(0.5*coverage, -f.distance);
    let radius = f.radius;
    let depth = min(layer.material.y, radius * 0.96);
    let power = layer.material.x;
    let dome = max(0., 1.-inset/radius);
    let profile = layer.profiles;
    let lip = max(0.85, mix(0.24*depth + 0.017*min(radius, 2.*depth),
                           profile.x, layer.response.w));
    let t = inset/lip;
    // Keep fine detail at the silhouette. Use the same physical filter
    // footprint throughout the interior, independent of backdrop resolution.
    let edge = 1.-smoothstep(0., max(0.01, profile.w), inset);
    let frost = v.frost * (1.-edge*(1.-layer.response.x));
    let axis = n/frame.viewport.xy;
    let center = p/frame.viewport.xy;
    let interior = min(0.043*radius, 0.105*depth)*power*dome;
    // The thin return at the edge bends in the opposite direction. Its
    // strength and falloff do not follow the inner, dispersive ray.
    let outer_width = max(profile.z, 0.01);
    let u = min(1.,inset/outer_width);
    let outward = min(profile.y, radius) * (1.-u*u*(3.-2.*u));
    // d(source inset)/d(inset) = 1 + outer_rate - inner_rate.
    let outer_rate = min(profile.y,radius) * (6.*u*(1.-u)/outer_width);
    let base = center + axis*(outward-interior);
    var light: vec3f;
    var highlight = 0.;
    // Most of a large panel has no measurable rim deflection. Avoid the
    // spectral and reflection work there, including for a neutral material.
    if t >= 4.5 || dome <= 0. || power <= 0. || depth <= 0. {
        light = ray_sample(base, axis, max(frost, min(1.95, outer_rate*0.28867513)));
    } else {
        let denom = 0.72 + 0.28*t;
        let roll = exp(-0.94*t*t/denom) * smoothstep(0.,0.49,dome);
        let si = 0.99*roll;
        let ci = sqrt(max(0., 1.-si*si));
        light = spectral_ray(base, axis, v.indices, depth, power, frost, roll, si, ci,
                             (0.94*t*(1.44+0.28*t))/(denom*denom*lip), outer_rate);

        if roll > 0.002 {
            // Schlick reflectance is evaluated only on the meniscus. Mix a
            // real sample from outside the silhouette, filtered like the
            // transmitted ray. A flat field keeps its original colour.
            let f0 = v.f0;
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
            let lamps = bitcast<vec2f>(layer.spans.zw);
            let key = lamps.x * bell((1.-facing)*5.5);
            let fill = lamps.y * bell((1.+facing)*4.3);
            let extent = smoothstep(6., 65., radius/pt);
            let stripe = bell((inset - 0.88*pt)/max(0.76, 0.91*pt));
            let energy = layer.light.z * (0.050 + 0.136*extent) * bevel;
            // A broad return from the second light is strongest on the
            // opposite shoulder. Its colour comes from the actual backdrop.
            let return_light = max(reflected - light, vec3f(0.));
            light += return_light * (bevel * 0.14 * (0.28+fill) * focus);
            let shoulder = min(lamps.x, lamps.y) * extent * (0.055 + 0.04*facing*facing);
            highlight = energy*((key + 0.63*fill + shoulder)*stripe + (0.32*key+0.12*fill)*roll)*roll;
        }
    }

    // Spill from neighbouring artwork, using the existing low-frequency
    // view. Bring only positive colour differences into the glass.
    let bleed = layer.response.y * edge;
    if bleed > 0.001 {
        let spread = min(0.54*depth, 0.7*profile.w);
        let nearby = through(center + axis*(inset+spread), v.frost);
        light += max(nearby-light, vec3f(0.))*bleed;
    }
    // Keep art at the rim luminous. The label-bearing interior receives
    // the full adaptive response and the edge carries the reflected colour.
    light = finish_color(light, layer.tint, layer.light.w,
                         layer.response.z*(1.-0.84*edge*edge), highlight);
    if layer.treatment.y != 0. { light = contrast_color(layer, f.distance, light); }
    return vec4f(light*coverage, coverage + shadow*(1.-coverage));
}
