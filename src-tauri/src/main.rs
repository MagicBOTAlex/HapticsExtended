// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args = hapticsextended_lib::Args::from_env();

    if args.help {
        println!("{}", hapticsextended_lib::help());
        return;
    }
    if args.version {
        println!("hapticsextended {}", hapticsextended_lib::version());
        return;
    }

    if args.headless {
        std::process::exit(hapticsextended_lib::run_headless(args));
    }

    hapticsextended_lib::run_with(args);
}
