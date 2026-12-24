fn main() {
    glib_build_tools::compile_resources(&["data"], "data/segno.gresource.xml", "segno.gresource");
}
