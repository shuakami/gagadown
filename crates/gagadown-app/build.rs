use std::path::PathBuf;
use std::{env, fs};

fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    let windows = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    println!("cargo:rerun-if-changed=../../assets/app.manifest");
    println!("cargo:rerun-if-changed=../../assets/icon_256.rgba");
    let icon = fs::read(root.join("assets/icon_256.rgba")).unwrap();
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("tray.rgba"), tray_rgba(&icon)).unwrap();
    if !windows {
        return;
    }
    let assets = root.join("assets");
    let p = |n: &str| assets.join(n).display().to_string().replace('\\', "/");
    let ver = env::var("CARGO_PKG_VERSION").unwrap();
    let nums: Vec<&str> = ver.split('.').collect();
    let rc = format!(
        r#"1 ICON "{icon}"
1 24 "{manifest}"
1 VERSIONINFO
FILEVERSION {a},{b},{c},0
PRODUCTVERSION {a},{b},{c},0
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "GagaDown"
      VALUE "FileDescription", "GagaDown"
      VALUE "ProductName", "GagaDown"
      VALUE "FileVersion", "{ver}"
      VALUE "ProductVersion", "{ver}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
        icon = p("icon.ico"),
        manifest = p("app.manifest"),
        a = nums[0],
        b = nums[1],
        c = nums[2],
    );
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("res.rc");
    fs::write(&out, rc).unwrap();
    embed_resource::compile(&out, embed_resource::NONE).manifest_required().unwrap();
}

fn tray_rgba(icon: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; 32 * 32 * 4];
    for y in 0..32 {
        for x in 0..32 {
            let mut acc = [0u32; 4];
            for dy in 0..8 {
                for dx in 0..8 {
                    let i = (((y * 8 + dy) * 256) + x * 8 + dx) * 4;
                    let a = icon[i + 3] as u32;
                    for c in 0..3 {
                        acc[c] += icon[i + c] as u32 * a;
                    }
                    acc[3] += a;
                }
            }
            let o = (y * 32 + x) * 4;
            if acc[3] > 0 {
                for c in 0..3 {
                    out[o + c] = (acc[c] / acc[3]) as u8;
                }
            }
            out[o + 3] = (acc[3] / 64) as u8;
        }
    }
    out
}
