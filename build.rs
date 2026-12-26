use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=app.manifest");
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let icon = output.join("guard.ico");
    fs::write(&icon, draw_icon()).unwrap();
    let rc = output.join("guard.rc");
    fs::write(
        &rc,
        format!(
            "#pragma code_page(65001)\n100 ICON \"{}\"\n{}",
            icon.display().to_string().replace('\\', "/"),
            fs::read_to_string("app.rc").unwrap()
        ),
    )
    .unwrap();
    embed_resource::compile(rc, embed_resource::NONE)
        .manifest_required()
        .unwrap();
}

// A white padlock on a teal squircle, rendered at common shell icon sizes.
fn draw_icon() -> Vec<u8> {
    let mut out = vec![0, 0, 1, 0, 4, 0];
    let mut offset: u32 = 6 + 4 * 16;
    let mut images = Vec::new();
    for n in [16i32, 32, 48, 64] {
        let mut data = Vec::new();
        for word in [40, n, n * 2, 0x200001, 0, 0, 0, 0, 0, 0] {
            data.extend(word.to_le_bytes());
        }
        for row in (0..n).rev() {
            for col in 0..n {
                let (mut alpha, mut white) = (0u32, 0u32);
                for i in 0..16 {
                    let x = ((col * 4 + i % 4) as f32 + 0.5) / (4 * n) as f32 - 0.5;
                    let y = ((row * 4 + i / 4) as f32 + 0.5) / (4 * n) as f32 - 0.5;
                    if x.powi(4) + y.powi(4) > 0.48f32.powi(4) {
                        continue;
                    }
                    alpha += 1;
                    let arch = x.hypot((y + 0.12).min(0.0));
                    let body = (x.abs() - 0.19)
                        .max(0.0)
                        .hypot(((y - 0.1).abs() - 0.11).max(0.0))
                        < 0.048;
                    let hole =
                        x.hypot(y - 0.08) < 0.054 || (x.abs() < 0.025 && (0.08..0.18).contains(&y));
                    if (body && !hole) || (y < 0.0 && (0.098..0.17).contains(&arch)) {
                        white += 1;
                    }
                }
                for c in [130, 142, 9] {
                    data.push(((c * (alpha - white) + 255 * white) / alpha.max(1)) as u8);
                }
                data.push((255 * alpha / 16) as u8);
            }
        }
        data.resize(data.len() + (((n + 31) / 32) * 4 * n) as usize, 0);
        out.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(offset.to_le_bytes());
        offset += data.len() as u32;
        images.extend(data);
    }
    out.extend(images);
    out
}
