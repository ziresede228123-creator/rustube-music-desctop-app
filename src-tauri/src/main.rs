// Предотвращает появление окна консоли на Windows в релизной сборке.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    rustube_music_desktop_app_lib::run()
}
