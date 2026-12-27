fn main() {
    winres::WindowsResource::new()
        .set_icon("pulse.ico")
        .set("FileDescription", "Пульс — мониторинг системы")
        .compile()
        .unwrap();
}
