fn main() {
    #[cfg(target_os = "macos")]
    {
        use x2::calls::{calendar, Call};
        println!("allowed {} not_asked {}", calendar::allowed(), calendar::not_asked());
        let (tx, rx) = std::sync::mpsc::channel();
        calendar::ask(move |ok| { let _ = tx.send(ok); });
        println!("ask answered {:?}", rx.recv_timeout(std::time::Duration::from_secs(20)));
        println!("allowed {}", calendar::allowed());
        for e in calendar::events() { println!("{e:?}"); }
        let _: Option<Call> = None;
    }
}
