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
    // At a saddle the gradient of a smooth union vanishes. The contour
    // needs a sharp zero crossing, but magnifying a blurred shadow by
    // the same factor would cut a bright slit through the contact patch.
    return normalized_field(q,sheet,0.50).distance;
}

// All four vertices of a cropped quad share the direction of its short
// axis and its optical profile. Avoid reading the part again per fragment.
@vertex
fn projected_placement(@builtin(vertex_index) n: u32, @builtin(instance_index) index: u32) -> Vertex {
    let layer = sheets[index];
    let profile = layer.profiles;
    let steep = select(0.,smoothstep(3.,10.,profile.y/max(0.001,profile.z)),profile.z > 0.);
    let strength = smoothstep(0.,frame.viewport.z,profile.y);
    var axis = vec2f(0.);
    if layer.spans.y == 1u && layer.material.x > 0. && layer.material.y > 0. {
        let part = parts[layer.spans.x];
        let extent = part.rect.zw;
        let short = max(0.001,min(extent.x,extent.y));
        let roundness = smoothstep(0.82,1.,part.corner.x/short);
        let aspect = smoothstep(0.,0.5,abs(extent.x-extent.y)/short);
        // The inverse stretch maps local normals to screen space. The
        // axis occurs twice in the projection, so pack sqrt(k).
        let direction = select(part.corner.yz,part.corner.zw,extent.x > extent.y);
        let k = 2.4*layer.material.x*aspect*roundness;
        axis = direction*sqrt(k/max(0.0001,dot(direction,direction)));
    }
    return place_glass(n,index,vec4f(axis,steep,strength));
}

// An elongated lens thins faster across its short axis. Turn the ray on
// the shoulder without changing the distance from the cap centre. Thus a
// straight rail tapers, but a concentric circular rail keeps its radius.
// The lighting normal and the actual contour never rotate with the ray.
fn shoulder_ray(short_axis: vec2f, n: vec2f, inset: f32, weight: f32) -> vec2f {
    let falloff = max(0.,1.-1.2*inset);
    let roll = smoothstep(0.03,0.14,inset)*fourth(falloff)*falloff;
    return normalize(n+weight*roll*dot(short_axis,n)*short_axis);
}

fn projected_light(rgb: vec3f, n: vec2f, d: f32, radius: f32, layer: Sheet, steep: f32) -> vec3f {
    let pt = frame.viewport.z;
    // The widest light falls below 1/100000 by 28 points. Reduce the
    // energy on small handles so highlights do not cover the whole face.
    if d >= 28.*pt || layer.light.z <= 0. { return rgb; }
    let facing = clamp(dot(n,layer.light.xy), -1., 1.);
    let lamps = bitcast<vec2f>(layer.spans.zw);
    let gain = layer.light.z * (0.05 + 0.95*smoothstep(6.,61.,radius/pt));
    let lamp = select(lamps.y,lamps.x,facing >= 0.);
    let polar = fourth(facing);
    let wide = bell(d/((8.+7.*steep)*pt))*(1.-smoothstep(20.*pt,28.*pt,d));
    let narrow = bell((d-1.16*pt)/max(0.72,1.23*pt));
    let edge = bell((d-0.48*pt)/max(0.58,0.65*pt));
    let chroma = max(rgb.r,max(rgb.g,rgb.b)) - min(rgb.r,min(rgb.g,rgb.b));
    // Keep dark blue and violet visible between brighter spectral bands
    // when a very thin return is averaged with its neutral substrate.
    let pigment = smoothstep(0.07-0.045*steep,0.42-0.27*steep,chroma);
    let side = 1.-facing*facing;
    let lateral = side*side*gain*min(1.,lamps.x+lamps.y);
    // A dark terminator followed by diffuse return from the substrate.
    // Keep the hue of saturated substrates, even under the fill light.
    let cut = bell((d-0.26*pt)/max(0.50,0.47*pt));
    var c = rgb * (1.-(0.44*edge+0.52*cut)*lateral);
    let inner = bell((d-3.3*pt)/max(1.,2.5*pt));
    c += lateral*inner*(1.-c)*(0.065+0.38*c*pigment);

    // Split the glint relative to the light direction. Adjacent spectral
    // lobes share one envelope. Their offset vanishes at zero dispersion.
    let split = min(1.,layer.material.w*9.) * layer.material.x * pigment;
    let rim = bell((d-1.46*pt)/max(0.85,1.04*pt));
    let shift = clamp((d/pt-1.46)*0.25+facing*6.5+0.18,-1.,1.);
    let spectrum = vec3f(0.5+0.5*shift,1.,0.5-0.5*shift);

    // A concentrated source overtakes even a saturated reflection on
    // steep return profiles. It falls off quickly around the shoulders.
    let blaze = polar*polar;
    let lobe = mix(blaze*blaze,1.-smoothstep(0.00055,0.0026,side),steep);
    let core = mix(polar,lobe,pigment);
    let peak = narrow+steep*pigment*1.60*bell((d-2.07*pt)/max(1.,1.34*pt));
    let specular = gain*lamp*0.52*(core*peak+(0.28+0.07*steep)*wide*polar*(1.-pigment));
    let glint = lateral*(1.-steep)*rim*split*(0.54*spectrum+1.65*c)*(1.-cut);
    // Keep a thin neutral lip outside the coloured reflection.
    let glaze = steep*gain*lamp*0.34*polar*edge;
    return mix(c,vec3f(1.),min(vec3f(1.),specular+glaze+glint));
}

// A narrow return band can compress tens of backdrop pixels into one
// screen pixel. Integrate along the actual cubic instead of widening the
// silhouette. Subpixel insets never leave the physical return profile.
fn filter_return(origin: vec2f, axis: vec2f, ray: vec2f, profile: vec4f,
                 d: f32, coverage: f32, bend: vec3f, refraction: vec2f) -> vec3f {
    let mid = origin - refraction*bend.g;
    let step = coverage*0.125;
    let start = d-3.5*step;
    var sum = vec3f(0.);
    var first = vec3f(0.);
    var last = vec3f(0.);
    for (var i = 0u; i < 8u; i++) {
        let depth = start+f32(i)*step;
        let reach = profile.y*(1.-smoothstep(0.,profile.z,depth));
        let uv = mid+axis*(d-depth)+ray*reach;
        last = textureSampleLevel(background,filtering,uv,0.).rgb;
        if i == 0u { first = last; }
        sum += last;
    }
    // For a small translation of a box filter, only its endpoints
    // contribute to the derivative. Share taps across spectral channels.
    let width = profile.y*(smoothstep(0.,profile.z,d+0.5*coverage)-
                           smoothstep(0.,profile.z,d-0.5*coverage));
    let delta = (ray*width+axis*coverage)*frame.viewport.xy;
    let slope = dot(refraction*frame.viewport.xy,delta)/max(1.,dot(delta,delta));
    let shift = clamp((bend-vec3f(bend.g))*slope,vec3f(-0.125),vec3f(0.125));
    return clamp(sum*0.125+(last-first)*shift,vec3f(0.),vec3f(1.));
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
    let broad = smoothstep(0.25,0.7,profile.z/f.radius)*v.rim.w;
    if any(v.rim.xy != vec2f(0.)) && dome > 0.16 && dot(n,n) > 0.5 {
        // A narrow return band only rounds the very tip. Preserve thin
        // slider tracks there and allow a broad meniscus to taper further.
        let weight = mix(0.14+0.26*automatic,1.,broad);
        let direction = shoulder_ray(v.rim.xy,n,d/f.radius,weight);
        ray_axis = direction/frame.viewport.xy;
        base += (ray_axis-axis)*min(f.radius-d-interior,1.5*depth);
    }
    var outer_rate = 0.;
    let origin = base;
    var return_ray = vec2f(0.);
    if d < profile.z && profile.y > 0. {
        let u = d/profile.z;
        let outward = profile.y*(1.-u*u*(3.-2.*u));
        // A deep, compressed reflection looks back towards the substrate
        // rather than sliding sideways off the rounded end of a panel.
        let lift = (1.-broad)*fourth(n.x)*(1.32+1.66*max(n.y,0.));
        let shift = frame.reflection.xy;
        let vertical = vec2f(0.52*n.x,n.y*(2.-n.y*n.y));
        let ray = mix(n+vec2f(0.,lift),vertical,v.rim.z*smoothstep(0.52,0.82,abs(n.y)));
        // The shift reverses naturally on opposing edges. Keep the
        // displacement inside the two-depth allowance in Batch::ray_bounds.
        let tangent = vec2f(-n.y,n.x);
        return_ray = clamp(ray+tangent*shift,vec2f(-2.),vec2f(2.))/frame.viewport.xy;
        base += return_ray*outward;
        outer_rate = profile.y*(6.*u*(1.-u)/profile.z);
    }
    // Crossfade into integration as the footprint expands. Frost has its
    // own diffusion pyramid. Keep the two paths continuous during a morph.
    var rgb = vec3f(0.);
    var integrate = 0.;
    if outer_rate > 4. {
        integrate = smoothstep(4.,8.,outer_rate)*(1.-smoothstep(0.02,0.65,frost));
    }
    var bend = vec3f(0.);
    var roll = 0.;
    var ci = 1.;
    if t >= 4.5 || depth <= 0. || power <= 0. || dome <= 0. {
        if integrate < 1. {
            rgb = ray_sample(base,axis,max(frost,min(1.95,outer_rate*0.28867513)));
        }
    } else {
        let a = 0.94 - response.w*0.04;
        let b = 0.28 + response.w*0.02;
        let denom = 1.-b+b*t;
        roll = exp(-a*t*t/denom)*smoothstep(0.,0.49,dome);
        let si = 0.99*roll;
        ci = sqrt(max(0.,1.-si*si));
        if integrate < 1. {
            let rate = (a*t*(2.-2.*b+b*t))/(denom*denom*lip);
            rgb = spectral_ray(base,ray_axis,v.indices,depth,power,frost,roll,si,ci,rate,outer_rate);
        }
        if integrate > 0. {
            let k = sqrt(v.indices*v.indices-si*si);
            bend = depth*si*(k-ci)/(ci*k+si*si);
        }
    }
    if integrate > 0. {
        let filtered = filter_return(origin,axis,return_ray,profile,d,coverage,bend,ray_axis);
        rgb = mix(rgb,filtered,integrate);
    }
    // At an oblique angle the receding shoulder transmits more of the
    // local background as the reflected image leaves the field of view.
    if v.rim.z > 0. && d < profile.z {
        let tilt = dot(n,vec2f(-n.y,n.x)*frame.reflection.xy);
        let exposure = smoothstep(0.,0.06,tilt)*v.rim.z*(1.-smoothstep(0.65,1.,d/profile.z));
        if exposure > 0. {
            rgb = mix(rgb,through(center,frost),exposure);
        }
    }
    // Keep the grazing reflection of a plain lens. Custom profiles
    // supply their own return ray with an explicit displacement.
    if automatic > 0. && roll > 0.002 {
        let g = 1.-ci;
        let fresnel = v.f0+(1.-v.f0)*fourth(g)*g;
        let reflected = ray_sample(center+axis*(0.66*depth*roll),axis,max(frost,0.7*roll));
        rgb = mix(rgb, reflected, automatic*roll*fresnel*smoothstep(0.,0.18,power));
    }
    let bleed = response.y*edge;
    if bleed > 0.001 {
        let spread = min(0.54*depth,0.7*profile.w);
        rgb += max(through(center+axis*(d+spread),v.frost)-rgb,vec3f(0.))*bleed;
    }
    rgb *= 1.-attenuation*smoothstep(0.,0.26*f.radius,d);
    rgb = finish_color(rgb,layer.tint,layer.light.w,response.z*(1.-0.84*edge*edge),0.);
    rgb = projected_light(rgb,n,d,f.radius,layer,v.rim.z);
    if layer.treatment.y != 0. { rgb = contrast_color(layer,f.distance,rgb); }
    return vec4f(rgb*coverage,coverage+shadow*(1.-coverage));
}
