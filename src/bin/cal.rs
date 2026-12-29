fn main() {
    #[cfg(target_os = "macos")]
    { println!("report {:?}", x2::calls::report()); x2::calls::ask_for_titles(); std::thread::sleep(std::time::Duration::from_secs(8)); println!("asked, still running"); }
}
