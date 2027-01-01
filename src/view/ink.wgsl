// Instanced quads. Distances are in device pixels. Text is rasterised once
// per glyph and size. Moving glyphs can soften inside their own atlas cells.
struct Vary {
 @builtin(position) pos: vec4f,
 @location(0) dp: vec2f,
 @location(1) size: vec2f,
 @location(2) tint: vec4f,
 @location(3) atlas: vec4f,
 @location(4) param: vec4f,
 @location(5) @interpolate(flat) mask: u32,
};
struct InkMask {
 part: Part,
 tint: vec4f,
 clip: vec4f,
}
@group(1) @binding(0) var<storage, read> masks: array<InkMask>;
@group(0) @binding(0) var glyphs: texture_2d<f32>;
@group(0) @binding(1) var linear_samp: sampler;
@group(0) @binding(2) var<uniform> viewport: vec4f;

@vertex fn vertex(@builtin(vertex_index) n:u32, @location(0) rect:vec4f, @location(1) tint:vec4f,
                  @location(2) atlas:vec4f, @location(3) param:vec4f)->Vary {
 var out: Vary;
 let unit=vec2f(f32(n&1u),f32(n>>1u))-0.5;
 let kind=f32(u32(param.w)&3u);
 out.mask=u32(param.w)>>2u;
 let padding=select(3.,0.,kind>0.5 && kind<2.5);
 let q=unit*(rect.zw + vec2f(select(padding,2.*param.y,kind==1.)));
 let axis=vec2f(cos(param.z),sin(param.z));
 let p=rect.xy+q.x*axis+q.y*vec2f(-axis.y,axis.x);
 out.pos=vec4f((p/viewport.xy-0.5)*vec2f(2,-2),0,1);
 out.dp=q; out.size=rect.zw; out.tint=tint;out.atlas=atlas;out.param=vec4f(param.xyz,kind);
 return out;
}
fn ink_round_box(p:vec2f,r:f32)->f32{
 let q=p+r;
 return length(max(q,vec2f(0)))+min(max(q.x,q.y),0.)-r;
}
@fragment fn fragment(v:Vary)->@location(0) vec4f{
 var a=1.;
 var rgb=v.tint.rgb;
 var tint=vec4f(0.);
 if (v.mask!=0u) {
    let m=masks[v.mask-1u];
    let p=v.pos.xy/viewport.z;
    if (any(p<m.clip.xy) || any(p>=m.clip.zw)) { return vec4f(0.); }
    if (m.tint.a!=0.) {
       let d=contour(p,m.part).x*viewport.z;
       tint=vec4f(m.tint.rgb,clamp(0.5-d,0.,1.)*m.tint.a);
    }
 }
 if(v.param.w>2.5){
    // The host view occupies the glyph atlas binding for this instance.
    let uv=v.atlas.xy+(v.dp/v.size+0.5)*v.atlas.zw;
    let color=textureSampleLevel(glyphs,linear_samp,uv,0.);
    let d=ink_round_box(abs(v.dp)-v.size*.5,v.param.x);
    return vec4f(mix(color.rgb,tint.rgb,tint.a),v.tint.a*color.a*clamp(0.5-d,0.,1.));
 }
 if(tint.a!=0.){ rgb=mix(rgb,tint.rgb,tint.a); }
 if(v.param.w>1.5){
    // Local analytic refraction of a horizontal two-colour rail under a thumb.
    let p=v.dp*2.0/v.size;
    let l=length(p);
    let cover=1.-smoothstep(1.-2./v.size.y,1.,l);
    let bevel=smoothstep(.35,1.,l);
    let glass=p*(1.-.48*bevel);
    let rail=1.-smoothstep(.15,.23,abs(glass.y));
    let n=p/max(l,.01);
    let sun=pow(abs(dot(n,normalize(vec2f(.65,.8)))),4.);
    let rim=(.25+.7*sun)*smoothstep(.72,1.,l);
    let glint=exp(-19.*dot(p-vec2f(-.32,-.43),p-vec2f(-.32,-.43)));
    let env=vec3f(.43,.64,.83)*(.5+0.25*(-p.y));
    let base=mix(env,mix(rgb,vec3f(.52,.72,.82),smoothstep(-.07,.07,glass.x)),rail);
    return vec4f(mix(base,vec3f(1.),min(1.,rim+glint*.49)),cover*(.45+.53*max(rail,rim)+.36*glint));
 }else if(v.param.w>0.5){
    let uv=v.atlas.xy+(v.dp/v.size+0.5)*v.atlas.zw;
    if(v.param.x>0.){
       // Clamp to the centers of the transparent one-texel gutters, including
       // the center tap on the expanded quad. Neighbouring glyphs never bleed.
       let pad=vec2f(0.5)/vec2f(textureDimensions(glyphs,0));
       let lo=v.atlas.xy-pad;
       let hi=v.atlas.xy+v.atlas.zw+pad;
       let u=vec2f(0.92388,0.38268)*v.param.x;
       let w=vec2f(-u.y,u.x);
       let center=textureSampleLevel(glyphs,linear_samp,clamp(uv,lo,hi),0.).r;
       let ring=textureSampleLevel(glyphs,linear_samp,clamp(uv+u,lo,hi),0.).r
               +textureSampleLevel(glyphs,linear_samp,clamp(uv-u,lo,hi),0.).r
               +textureSampleLevel(glyphs,linear_samp,clamp(uv+w,lo,hi),0.).r
               +textureSampleLevel(glyphs,linear_samp,clamp(uv-w,lo,hi),0.).r;
       a=0.25*center+0.1875*ring;
    }else{
       a=textureSampleLevel(glyphs,linear_samp,uv,0.).r;
    }
 }else{
    let r=v.param.x;
    let box_d=abs(v.dp)-v.size*.5;
    var d:f32;
    if(v.atlas.z>0.){
       d=curve_field(box_d,v.atlas).x;
    }else{
       d=ink_round_box(box_d,r);
    }
    let edge=select(d,abs(d+0.5*v.param.y)-v.param.y*.5,v.param.y>0.);
    a=clamp(0.5-edge,0.,1.);
 }
 return vec4f(rgb,v.tint.a*a);
}
