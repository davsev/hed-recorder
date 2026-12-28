fn main() {
    println!("cargo:rerun-if-changed=assets/icon/hed.ico");
    // The icon Windows shows for hed.exe itself.
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("assets/icon/hed.ico")
        .compile()
        .expect("embed the Windows icon");
}
