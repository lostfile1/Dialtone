//! For trying the lock: `setlock PASSPHRASE`.
fn main() {
    dtsaver::set_lock(&std::env::args().nth(1).expect("a passphrase")).unwrap();
}
