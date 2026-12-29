// Shared by refractive surfaces and the ink they cover.
struct Part {
    rect: vec4f,
    corner: vec4f,
    flow: vec4f, // displacement in pixels, transverse projection in inverse pixels
    curve: vec4f, // reciprocal axes, exponent and reciprocal exponent; zero for circular corners
}

// First-order signed distance and analytic outward normal in one quadrant.
// Normalize before raising to a power, including in the shadow margin far
// outside tiny corners. The common quartic path needs no pow instructions.
fn curve_field(box_d: vec2f, curve: vec4f) -> vec3f {
    let u = box_d*curve.xy + 1.;
    if min(u.x,u.y) <= 0. {
        let axial = select(vec2f(0,1), vec2f(1,0), box_d.x > box_d.y);
        return vec3f(max(box_d.x, box_d.y), axial);
    }
    let extent = max(u.x,u.y);
    let v = u / extent;
    var powers: vec2f;
    var norm: f32;
    if curve.z == 4. {
        let square = v*v;
        powers = square*square;
        norm = sqrt(sqrt(powers.x+powers.y));
    } else {
        powers = pow(v,vec2f(curve.z));
        norm = pow(powers.x+powers.y,curve.w);
    }
    let gradient = curve.xy * (powers / max(v,vec2f(1e-12)));
    let inv = inverseSqrt(max(1e-30,dot(gradient,gradient)));
    let distance = (extent*norm - 1.) * (powers.x + powers.y) / norm * inv;
    return vec3f(distance,gradient*inv);
}

// Undo the stretch, then the signed shear. Use the transpose of the full
// inverse Jacobian for the normal so the meniscus follows the moving rim.
fn contour(p: vec2f, part: Part) -> vec4f {
    let inv = mat2x2f(part.corner.yz, part.corner.zw);
    let unscaled = inv * (p - part.rect.xy);
    let t = dot(unscaled, part.flow.zw);
    let delta = unscaled - part.flow.xy * (t*t - 0.25);
    let r = part.corner.x;
    let box_d = abs(delta) - part.rect.zw;
    var local: vec2f;
    var d: f32;
    if part.curve.z > 0. {
        let curve = curve_field(box_d,part.curve);
        local = curve.yz;
        d = curve.x;
    } else {
        let corner = box_d + r;
        let outer = max(corner, vec2f(0));
        let radial = length(outer);
        let axial = select(vec2f(0,1), vec2f(1,0), corner.x > corner.y);
        local = select(axial, outer / max(radial, 0.0001), radial > 0.0001);
        d = radial + min(0., max(corner.x, corner.y)) - r;
    }
    let gradient = local * sign(delta);
    let normal = inv * (gradient - part.flow.zw * (2.*t*dot(gradient, part.flow.xy)));
    let metric = inverseSqrt(max(0.25, dot(normal,normal)));
    return vec4f(d * metric, normal * metric, max(1., r * metric));
}
