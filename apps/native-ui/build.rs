fn main() {
    #[cfg(windows)]
    {
        static_vcruntime::metabuild();
        let mut res = tauri_winres::WindowsResource::new();
        res.set_icon("../../assets/brand/pulse-icon.ico");
        if let Err(e) = res.compile() {
            println!("cargo:warning=Could not embed Windows icon: {e}");
        }
    }
}
