fn main() {
    slint_build::compile_with_config("ui/bench.slint", matte_app_build::config())
        .expect("compiling the .slint UI");
    println!("cargo:rerun-if-changed=../../ui");
    println!(
        "cargo:rerun-if-changed={}",
        matte_app_build::design_system_dir().display()
    );
}
