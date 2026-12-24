fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=cpp");
    let include = std::env::var("DEP_CRENGINE_INCLUDE").expect("set by kashkol-crengine");
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .opt_level(2)
        .warnings(false)
        .define("NDEBUG", None)
        .includes(std::env::split_paths(&include))
        .file("cpp/bridge.cpp")
        .compile("kashkol_bridge");
}
