fn main() {
    #[cfg(all(windows, feature = "desktop"))]
    {
        println!("cargo:rerun-if-changed=ui/photocut.ico");
        winresource::WindowsResource::new()
            .set_icon("ui/photocut.ico")
            .set("ProductName", "PhotoCut")
            .set("FileDescription", "PhotoCut | 四点透视矫正与批量选片")
            .compile_for("photo-cut")
            .expect("Unable to embed Windows icon");
    }
}
