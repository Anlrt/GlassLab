// Projected glass. All geometry and sample coordinates are in physical
// pixels. Retain the study's two light sources and projected contact shadow
// while sharing the renderer's spectral filtering and material controls.

fn fourth(x: f32) -> f32 {
    let square = x*x;
    return square*square;
}

// The shadow needs no surface gradient on a rigid round part. Fusion and
// shear still need the exact field, especially at a collapsing neck.
fn projected_distance(p: vec2f, sheet: Sheet, d: f32) -> f32 {
    if sheet.shade.x == 0. { return d; }
    let q = p - vec2f(0., sheet.shade.x);
    let part = parts[sheet.spans.x];
    if sheet.spans.y == 1u && part.curve.z == 0. &&
        all(part.corner.yzw == vec3f(1.,0.,1.)) && all(part.flow.xy == vec2f(0.)) {
        let corner = abs(q-part.rect.xy) - part.rect.zw + part.corner.x;
        return length(max(corner,vec2f(0.))) + min(0.,max(corner.x,corner.y)) - part.corner.x;
    }
    return field(q,sheet).distance;
}

fn steep_return(profile: vec4f) -> f32 {
    return select(0.,smoothstep(3.,10.,profile.y/max(1.,profile.z)),profile.z > 0.);
}

// An elongated lens thins faster across its short axis. Turn the ray on
// the shoulder without changing the distance from the cap centre. Thus a
// straight rail tapers, but a concentric circular rail keeps its radius.
// The lighting normal and the actual contour never rotate with the ray.
fn shoulder_ray(part: Part, n: vec2f, inset: f32, power: f32) -> vec2f {
    let extent = part.rect.zw;
    let short = max(0.001,min(extent.x,extent.y));
    let roundness = smoothstep(0.82,1.,part.corner.x/short);
    let aspect = smoothstep(0.,0.5,abs(extent.x-extent.y)/short);
    let falloff = max(0.,1.-1.2*inset);
    let roll = smoothstep(0.03,0.14,inset)*fourth(falloff)*falloff;
    let k = 2.4*power*aspect*roundness*roll;
    // Columns of the inverse stretch map local normals to screen space.
    let short_axis = select(part.corner.yz,part.corner.zw,extent.x > extent.y);
    let weight = k*dot(short_axis,n)/max(0.0001,dot(short_axis,short_axis));
    return normalize(n+weight*short_axis);
}

fn projected_light(rgb: vec3f, n: vec2f, d: f32, radius: f32, layer: Sheet) -> vec3f {
    let pt = frame.viewport.z;
    // The widest light falls below 1/100000 by 28 points. Reduce the
    // energy on small handles so highlights do not cover the whole face.
    if d >= 28.*pt || layer.light.z <= 0. { return rgb; }
    let facing = clamp(dot(n,layer.light.xy), -1., 1.);
    let lamps = bitcast<vec2f>(layer.spans.zw);
    let gain = layer.light.z * (0.05 + 0.95*smoothstep(6.,61.,radius/pt));
    let lamp = select(lamps.y,lamps.x,facing >= 0.);
    let polar = fourth(facing);
    let wide = bell(d/(8.*pt));
    let narrow = bell((d-1.16*pt)/max(0.72,1.23*pt));
    let edge = bell((d-0.48*pt)/max(0.58,0.65*pt));
    let chroma = max(rgb.r,max(rgb.g,rgb.b)) - min(rgb.r,min(rgb.g,rgb.b));
    let pigment = smoothstep(0.07,0.42,chroma);
    let side = 1.-facing*facing;
    let lateral = side*side*gain*min(1.,lamps.x+lamps.y);
    // A dark terminator followed by diffuse return from the substrate.
    // Keep the hue of saturated substrates, even under the fill light.
    var c = rgb * (1.-(0.56-0.18*pigment)*edge*lateral);
    let inner = bell((d-3.3*pt)/max(1.,2.8*pt));
    c += lateral*inner*(1.-c)*(0.065+0.25*c*pigment);

    // Split the glint relative to the light direction. Adjacent spectral
    // lobes share one envelope. Their offset vanishes at zero dispersion.
    let split = min(1.,layer.material.w*9.) * layer.material.x * pigment;
    let rim = bell((d-1.46*pt)/max(0.85,1.04*pt));
    let shift = clamp((d/pt-1.46)*0.35+facing*3.5+0.28,-1.,1.);
    let spectrum = vec3f(0.52+0.48*shift,1.,0.52-0.48*shift);

    // A concentrated source overtakes even a saturated reflection on
    // steep return profiles. It falls off quickly around the shoulders.
    let steep = steep_return(layer.profiles);
    let blaze = polar*polar;
    let lobe = mix(blaze*blaze,1.-smoothstep(0.,0.0012,side),steep);
    let core = mix(polar,lobe,pigment);
    let peak = narrow+steep*pigment*1.68*rim;
    let specular = gain*lamp*0.52*(core*peak+0.28*wide*polar*(1.-pigment));
    let glint = lateral*(1.-steep)*rim*split*(0.46*spectrum+0.89*c);
    return mix(c,vec3f(1.),min(vec3f(1.),specular+glint));
}

@fragment
fn projected(v: Vertex) -> @location(0) vec4f {
    let p = v.position.xy + frame.tile.xy;
    let layer = sheets[v.index];
    let f = field(p,layer);
    let n = f.normal;
    let coverage = edge_area(f.distance,n);
    let opaque = layer.treatment.x != 0.;
    let shadow_gain = layer.shade.z;
    var shadow = 0.;
    var attenuation = 0.;
    if shadow_gain > 0. && (!opaque || coverage < 1.) {
        let blur = max(1.,layer.shade.y);
        let foot = projected_distance(p,layer,f.distance)/blur + 0.33;
        let contact = bell(f.distance / (0.61 * blur));
        shadow = min(1.,shadow_gain*(1.10*bell(foot)+0.085*contact));
        if coverage <= 0. { return vec4f(0.,0.,0.,shadow); }
        attenuation = min(1.,shadow + shadow_gain*0.47*bell((foot+0.07)/0.59));
    }
    if coverage <= 0. { return vec4f(0.); }
    if opaque { return solid_pixel(layer,f.distance,coverage,shadow); }

    let d = max(0.5*coverage,-f.distance);
    let profile = layer.profiles;
    let response = layer.response;
    let power = layer.material.x;
    let depth = min(layer.material.y, f.radius);
    let dome = max(0.,1.-d/f.radius);
    let lip = max(0.9,mix(0.24*depth+0.017*min(f.radius,2.*depth),profile.x,response.w));
    let t = d/lip;
    let edge = 1.-smoothstep(0.,max(0.01,profile.w),d);
    let frost = v.frost*(1.-edge*(1.-response.x));
    let axis = n/frame.viewport.xy;
    let center = p/frame.viewport.xy;
    // Explicit profiles set the entire bend. The automatic profile also
    // keeps the shallow magnification of the original material.
    let automatic = 1.-response.w;
    let interior = min(0.043*f.radius,0.105*depth)*power*dome*automatic;
    var ray_axis = axis;
    var base = center - axis*interior;
    // A union has no single short axis. Its neck and any degenerate
    // normals must retain the original field. Cap the radius term so
    // shallow glass cannot extend the cached footprint of the substrate.
    let broad = smoothstep(0.25,0.7,profile.z/f.radius)*smoothstep(0.,1.,profile.y);
    if layer.spans.y == 1u && depth > 0. && power > 0. && dome > 0.16 && dot(n,n) > 0.5 {
        // A narrow return band only rounds the very tip. Preserve thin
        // slider tracks there and allow a broad meniscus to taper further.
        let weight = mix(0.14+0.26*automatic,1.,broad);
        let direction = shoulder_ray(parts[layer.spans.x],n,d/f.radius,power*weight);
        ray_axis = direction/frame.viewport.xy;
        base += (ray_axis-axis)*min(f.radius-d-interior,1.5*depth);
    }
    var outer_rate = 0.;
    if d < profile.z && profile.y > 0. {
        let u = d/profile.z;
        let outward = profile.y*(1.-u*u*(3.-2.*u));
        // A deep, compressed reflection looks back towards the substrate
        // rather than sliding sideways off the rounded end of a panel.
        let lift = (1.-broad)*fourth(n.x)*(1.32+1.66*max(n.y,0.));
        let steep = steep_return(profile);
        let vertical = vec2f(0.,n.y*(2.-n.y*n.y));
        let ray = mix(n+vec2f(0.,lift),vertical,steep*smoothstep(0.52,0.82,abs(n.y)));
        base += ray*outward/frame.viewport.xy;
        outer_rate = profile.y*(6.*u*(1.-u)/profile.z);
    }
    var rgb: vec3f;
    if t >= 4.5 || depth <= 0. || power <= 0. || dome <= 0. {
        rgb = ray_sample(base,axis,max(frost,min(1.95,outer_rate*0.28867513)));
    } else {
        let a = 0.94 - response.w*0.04;
        let b = 0.28 + response.w*0.02;
        let denom = 1.-b+b*t;
        let roll = exp(-a*t*t/denom)*smoothstep(0.,0.49,dome);
        let si = 0.99*roll;
        let ci = sqrt(max(0.,1.-si*si));
        let rate = (a*t*(2.-2.*b+b*t))/(denom*denom*lip);
        rgb = spectral_ray(base,ray_axis,v.indices,depth,power,frost,roll,si,ci,rate,outer_rate);
        // Keep the grazing reflection of a plain lens. Custom profiles
        // supply their own return ray with an explicit displacement.
        if automatic > 0. && roll > 0.002 {
            let g = 1.-ci;
            let fresnel = v.f0+(1.-v.f0)*fourth(g)*g;
            let reflected = ray_sample(center+axis*(0.66*depth*roll),axis,max(frost,0.7*roll));
            rgb = mix(rgb, reflected, automatic*roll*fresnel*smoothstep(0.,0.18,power));
        }
    }
    let bleed = response.y*edge;
    if bleed > 0.001 {
        let spread = min(0.54*depth,0.7*profile.w);
        rgb += max(through(center+axis*(d+spread),v.frost)-rgb,vec3f(0.))*bleed;
    }
    rgb *= 1.-attenuation*smoothstep(0.,0.26*f.radius,d);
    rgb = finish_color(rgb,layer.tint,layer.light.w,response.z*(1.-0.84*edge*edge),0.);
    rgb = projected_light(rgb,n,d,f.radius,layer);
    if layer.treatment.y != 0. { rgb = contrast_color(layer,f.distance,rgb); }
    return vec4f(rgb*coverage,coverage+shadow*(1.-coverage));
}
