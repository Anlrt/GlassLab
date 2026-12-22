// The native icon is generated directly in each Windows size. No design tool is
// needed to rebuild it. Each pixel is integrated in premultiplied space.
#[cfg(all(windows, feature = "desktop"))]
fn icon(side: usize) -> Vec<u8> {
    let mut image = Vec::new();
    for x in [
        40,
        side as u32,
        side as u32 * 2,
        0x00200001,
        0,
        0,
        0,
        0,
        0,
        0,
    ] {
        image.extend(x.to_le_bytes());
    }
    for y in (0..side).rev() {
        for x in 0..side {
            let mut px = [0u32; 4];
            for v in 0..4 {
                for u in 0..4 {
                    let s = 24. / side as f32;
                    let x = (x as f32 + 0.125 + u as f32 / 4.) * s - 12.;
                    let y = (y as f32 + 0.125 + v as f32 / 4.) * s - 12.;
                    let corner = (x.abs() - 5.2).max(0.).hypot((y.abs() - 5.2).max(0.));
                    if corner > 6.35 {
                        continue;
                    }
                    let mut color = [(64. - 1.9 * y) as u32, (36. - 1.4 * y) as u32, 12];
                    let p = (x - 0.2 * y) / 0.93;
                    let q = y + 0.25 * p;
                    for (radius, start, tint) in [
                        (9.3, 0.8, [243, 255, 170]),
                        (6.4, 1.55, [255, 213, 101]),
                        (3.5, 2.35, [255, 179, 174]),
                    ] {
                        if (p.hypot(q) - radius).abs() < 0.96
                            && (q.atan2(p) - start).rem_euclid(std::f32::consts::TAU) < 5.16
                        {
                            color = tint;
                        }
                    }
                    for j in 0..3 {
                        px[j] += color[j];
                    }
                    px[3] += 1;
                }
            }
            let n = px[3].max(1);
            image.extend([
                (px[0] / n) as u8,
                (px[1] / n) as u8,
                (px[2] / n) as u8,
                (px[3] * 255 / 16) as u8,
            ]);
        }
    }
    image.resize(image.len() + side * side.div_ceil(32) * 4, 0);
    image
}
#[cfg(all(windows, feature = "desktop"))]
fn main() {
    let sizes = [16usize, 20, 24, 32, 40, 48, 64, 96, 128, 256];
    let mut data = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut images = vec![];
    for side in sizes {
        let bytes = icon(side);
        data.extend([side as u8, side as u8, 0, 0, 1, 0, 32, 0]);
        data.extend((bytes.len() as u32).to_le_bytes());
        data.extend(((6 + 16 * sizes.len() + images.len()) as u32).to_le_bytes());
        images.extend(bytes);
    }
    data.extend(images);
    let path = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("lab.ico");
    std::fs::write(&path, data).unwrap();
    println!("cargo:rerun-if-changed=build.rs");
    let mut resource = winresource::WindowsResource::new();
    resource
        .set("ProductName", "Glass Lab")
        .set("FileDescription", "Glass Lab")
        .set_icon(&path.to_string_lossy());
    resource.compile().expect("Windows SDK resource compiler");
}
#[cfg(not(all(windows, feature = "desktop")))]
fn main() {}
