fn main() {
    // Bản debug (và test e2e) cần debug info để Slint testing backend tìm được phần tử theo id.
    let debug = std::env::var("PROFILE")
        .map(|p| p == "debug")
        .unwrap_or(false);
    let config = slint_build::CompilerConfiguration::new().with_debug_info(debug)
        // Ép style sáng: thanh cuộn của ListView/ScrollView theo chế độ tối của Windows nên bị đen.
        .with_style("fluent-light".into());
    slint_build::compile_with_config("ui/app.slint", config).expect("compile Slint UI");
}
