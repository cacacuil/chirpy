fn main() {
    // The interface's translations live at the repository root, shared by
    // every interface; the core compiles them because it formats notices.
    println!("cargo:rerun-if-changed=../../assets/i18n");
    ff_i18n::build::compile_catalogs("../../assets/i18n");
}
