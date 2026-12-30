// Optical bench for clear lenses over a bright diffuse substrate.
// The second field evaluation projects the silhouette onto the substrate.
// This is deliberately separate from the shipping Enhanced renderer.
@fragment
fn study(v: Vertex) -> @location(0) vec4f {
    let p = v.position.xy + frame.tile.xy;
    let layer = sheets[v.index];
    let f = field(p, layer);
    let pt = frame.viewport.z;
    let n = f.normal;
    let area = edge_area(f.distance, n);
    let blur = max(1., layer.shade.y);
    let foot = field(p - vec2f(0., layer.shade.x), layer);
    let foot_d = (foot.distance + 0.33*blur) / blur;
    let projection = bell(foot_d);
    let contact = bell(f.distance / (0.61 * blur));
    let shadow = layer.shade.z * (1.10 * projection + 0.085 * contact);
    if area <= 0. { return vec4f(0., 0., 0., shadow); }
    if layer.treatment.x != 0. {
        return solid_pixel(layer, f.distance, area, shadow);
    }

    // Fold the transmitted image at the lip. The reverse profile sees
    // colour outside the body even when the centre is over empty space.
    let d = max(0.5*area, -f.distance);
    let t = d / max(0.9, layer.profiles.x);
    let roll = exp(-0.9*t*t/(0.70 + 0.30*t));
    let si = 0.99*roll;
    let ci = sqrt(1. - si*si);
    let k = sqrt(v.indices*v.indices - si*si);
    let bend = min(f.radius,layer.material.y)*si*(k-ci)/(ci*k+si*si);
    let u = min(1., d/max(0.01, layer.profiles.z));
    let outward = layer.profiles.y*(1. - u*u*(3. - 2.*u));
    let axis = n/frame.viewport.xy;
    // At grazing angles a long ray picks up light from below, with the
    // sides seeing a wider portion of the floor than the poles.
    let lift = outward*pow(abs(n.x),4.)*(1.32+1.66*max(n.y,0.));
    let base = (p+vec2f(0.,lift))/frame.viewport.xy + axis*outward;
    let sigma = max(v.frost, roll*0.88);
    var rgb = ray_sample(base - axis*bend.g, axis, sigma);
    if bend.b - bend.r > 0.015 {
        rgb.r = ray_sample(base - axis*bend.r, axis, sigma).r;
        rgb.b = ray_sample(base - axis*bend.b, axis, sigma).b;
    }
    // A soft shadow is also visible through the clear interior. Retain
    // transmission at the lip, where rays arrive from farther away.
    let focus = bell((foot_d+0.07)/0.59);
    let attenuation = shadow + layer.shade.z*0.47*focus;
    rgb *= 1. - attenuation*smoothstep(0., 0.26*f.radius, d);
    let wide = bell(d/(8.*pt));
    let narrow = bell((d-1.14*pt)/max(0.73,1.59*pt));
    let edge = bell((d-0.58*pt)/max(0.64,0.79*pt));
    let facing = abs(dot(n, layer.light.xy));
    let polar = pow(clamp(facing,0.,1.),4.);
    let chroma = max(rgb.r,max(rgb.g,rgb.b)) - min(rgb.r,min(rgb.g,rgb.b));
    let pigment = smoothstep(0.07,0.42,chroma);
    let sheen = polar*(1.03*narrow*(1.-0.51*pigment)+0.36*wide*(1.-0.82*pigment));
    let waist = pow(abs(n.x),4.);
    rgb *= mix(vec3f(1.),vec3f(0.08,0.095,0.15),edge*waist);
    // Concentrate the reflected hue just past the silhouette.
    rgb += pigment*bell((d-2.95*pt)/max(1.,1.62*pt)) * rgb*(1.-rgb)*1.44;
    // Preserve a coloured return on the outside of an otherwise white glint.
    let glint = min(1.,sheen*layer.light.z);
    rgb = mix(rgb, vec3f(1.), glint*(1.-0.56*pigment*edge));
    if layer.treatment.y != 0. { rgb = contrast_color(layer, f.distance, rgb); }
    return vec4f(rgb*area, area + shadow*(1.-area));
}
