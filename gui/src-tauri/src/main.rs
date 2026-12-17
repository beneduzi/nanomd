// NanoMD - Main entry point
// Passes control to lib.rs for all application logic

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    nanomd_gui::run();
}
