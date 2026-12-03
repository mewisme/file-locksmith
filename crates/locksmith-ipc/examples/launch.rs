//! `cargo run -p locksmith-ipc --example launch -- <exe> <path>...`: starts `exe` with the paths
//! handed over like the Explorer integration does.
fn main() {
    #[cfg(windows)]
    {
        let mut a = std::env::args().skip(1);
        let exe = a.next().expect("exe");
        let paths: Vec<String> = a.collect();
        locksmith_ipc::launch_inherited(std::path::Path::new(&exe), 1, &paths).expect("launch");
    }
}
