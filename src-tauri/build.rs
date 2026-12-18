fn main() {
    println!("cargo:rerun-if-changed=src/image_io.m");
    cc::Build::new()
        .file("src/image_io.m")
        .flag("-fobjc-arc")
        .compile("td_image_io");
    println!("cargo:rustc-link-lib=framework=ImageIO");
    println!("cargo:rustc-link-lib=framework=CoreGraphics");
    tauri_build::build()
}
