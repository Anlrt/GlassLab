
@group(0) @binding(0) var<uniform> data:vec4f;
@group(0) @binding(1) var photo: texture_2d<f32>;
@group(0) @binding(2) var linear_filter: sampler;
@vertex fn vs(@builtin(vertex_index) n:u32)->@builtin(position) vec4f{
    return vec4f(vec2f(f32((n<<1u)&2u),f32(n&2u))*2.-1.,0.,1.);
}
@fragment fn fs(@builtin(position) pos:vec4f)->@location(0) vec4f{
    let uv=pos.xy/data.xy;
    if data.z == 3. && data.w > 0. {
        // Fit and crop in UV space. Never allocate a panorama-sized intermediate.
        let extent = data.xy / vec2f(textureDimensions(photo));
        let crop = extent / max(extent.x, extent.y);
        let source = textureSampleLevel(photo, linear_filter, (uv - 0.5) * crop + 0.5, 0.);
        return vec4f(mix(vec3f(0.005,0.012,0.038), source.rgb, source.a), 1.);
    }
    var c=vec3f(0.);
    if data.z == 6. {
        c=ridgeline(uv,data.x/data.y);
    }else if data.z == 5. {
        c=lagoon(uv,data.x/data.y);
    }else if data.z == 4. {
        c=polar(uv,data.x/data.y);
    }else if data.z<1.5{
        c=wallpaper(uv,data.x/data.y,u32(data.z));
    }else{
        let d=abs(fract(pos.xy/(data.y/18.)-.5)-.5);
        let grid=1.-smoothstep(.005,.028,min(d.x,d.y));
        let dotmask=1.-smoothstep(.025,.055,length(d));
        let tint=smoothstep(.04,.40,uv.y)*(1.-smoothstep(.6,.95,uv.y));
        c=vec3f(.046,.092,.17)+(vec3f(.06,.18,.23)*tint+vec3f(.12,.2,.26)*grid+vec3f(.47,.68,.79)*dotmask);
        c+=vec3f(.23,.71,.67)*(1.-smoothstep(.002,.004,abs(uv.y-.44-.095*sin(uv.x*16.))));
        c+=vec3f(.4,.25,.5)*(1.-smoothstep(.001,.003,abs(uv.y-.53-.07*sin(uv.x*20.))));
    }
    let top=1.-smoothstep(.0,.32,uv.y);
    let bottom=smoothstep(.72,1.,uv.y);
    c=mix(c,vec3f(.021,.048,.12),top*.25+bottom*.33);
    c=clamp(c,vec3f(0.),vec3f(1.));
    return vec4f(select(c/12.92,pow((c+.055)/1.055,vec3f(2.4)),c>vec3f(.04045)),1.);
}
