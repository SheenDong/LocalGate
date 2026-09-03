fn main() {
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=native/system_proxy.h");
        println!("cargo:rerun-if-changed=native/system_proxy.m");
        cc::Build::new()
            .file("native/system_proxy.m")
            .flag("-fobjc-arc")
            .flag("-mmacosx-version-min=11.0")
            .include("native")
            .compile("localgate_system_proxy");
        println!("cargo:rustc-link-lib=framework=CFNetwork");
        println!("cargo:rustc-link-lib=framework=CoreFoundation");
        println!("cargo:rustc-link-lib=framework=SystemConfiguration");
    }
    tauri_build::build()
}
