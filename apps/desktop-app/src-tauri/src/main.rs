// Release build-д консол цонх гаргахгүй (Windows)
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    mda_desktop::run()
}
